#!/usr/bin/env python3
"""
Parking Escape - Standalone Level Generator CLI Tool
Generates verified sliding-block puzzles using solution-guided constraint placement
and an exact bitboard A* solver to guarantee optimal minimum moves (par_moves).
"""

import argparse
from collections import defaultdict
import json
import os
import random
import sys
from typing import Dict, List, Optional, Set, Tuple


VEHICLE_KINDS_BY_LENGTH = {
    2: ["car_sedan_blue", "car_taxi_yellow", "car_hatchback_green", "car_police"],
    3: ["truck_delivery", "limo_white", "ambulance"],
    4: ["semi_truck", "bus_transit"],
}

OBSTACLE_KINDS = ["rock", "pillar", "barrier"]


class Vehicle:
    def __init__(
        self,
        kind: str,
        x: int,
        y: int,
        length: int,
        orientation: str,  # 'horizontal' or 'vertical'
        is_player: bool = False,
    ):
        self.kind = kind
        self.x = x
        self.y = y
        self.length = length
        self.orientation = orientation
        self.is_player = is_player

    def cells(self) -> List[Tuple[int, int]]:
        if self.orientation == "horizontal":
            return [(self.x + i, self.y) for i in range(self.length)]
        return [(self.x, self.y + i) for i in range(self.length)]

    def to_dict(self) -> dict:
        d = {
            "kind": self.kind,
            "x": self.x,
            "y": self.y,
            "length": self.length,
            "orientation": self.orientation,
        }
        if self.is_player:
            d["is_player"] = True
        return d


class Obstacle:
    def __init__(
        self,
        x: int,
        y: int,
        width: int = 1,
        height: int = 1,
        kind: Optional[str] = None,
    ):
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.kind = kind

    def cells(self) -> List[Tuple[int, int]]:
        return [
            (self.x + dx, self.y + dy)
            for dy in range(self.height)
            for dx in range(self.width)
        ]

    def to_dict(self) -> dict:
        d = {
            "x": self.x,
            "y": self.y,
            "width": self.width,
            "height": self.height,
        }
        if self.kind:
            d["kind"] = self.kind
        return d


def _solve_with_path(
    width: int,
    height: int,
    exit_row: int,
    vehicles: List[Vehicle],
    obstacles: Optional[List[Obstacle]] = None,
    max_states: int = 50000,
    return_path: bool = False,
    max_moves: Optional[int] = None,
) -> Optional[Tuple[int, List[Tuple[int, int, int]]]]:
    """
    Exact optimal A* solver using packed-integer states, bitboard occupancy,
    Dial's bucketed queue, and an admissible recursive blocking-chain heuristic.

    Returns (min_moves, path) where path is a list of (vehicle_idx, old_pos, new_pos)
    when return_path=True (or empty list when False), or None if unsolvable / cap exceeded.
    """
    player_idx = next((i for i, v in enumerate(vehicles) if v.is_player), None)
    if player_idx is None:
        return None

    n = len(vehicles)
    is_horiz = [v.orientation == "horizontal" for v in vehicles]
    v_lens = [v.length for v in vehicles]
    v_fixed = [v.y if is_horiz[i] else v.x for i, v in enumerate(vehicles)]
    init_pos = [v.x if is_horiz[i] else v.y for i, v in enumerate(vehicles)]
    dims = [width if is_horiz[i] else height for i in range(n)]
    max_pos = [dims[i] - v_lens[i] for i in range(n)]

    plen = v_lens[player_idx]
    if not is_horiz[player_idx] or v_fixed[player_idx] != exit_row:
        return None

    if init_pos[player_idx] + plen >= width:
        return (0, [])

    obs_mask = 0
    if obstacles:
        for obs in obstacles:
            for cx, cy in obs.cells():
                obs_mask |= 1 << (cy * width + cx)

    # Precompute bitmasks for every lane cell and every valid vehicle position
    bits_per_veh = 4 if max(width, height) <= 16 else 8
    pos_mask = (1 << bits_per_veh) - 1
    shifts = [i * bits_per_veh for i in range(n)]
    p_shift = shifts[player_idx]

    lane_bits: List[List[int]] = []
    veh_masks: List[List[int]] = []
    for i in range(n):
        vl = v_lens[i]
        fx = v_fixed[i]
        if is_horiz[i]:
            row_base = fx * width
            bits = [1 << (row_base + c) for c in range(width)]
        else:
            bits = [1 << (r * width + fx) for r in range(height)]
        masks = []
        for p in range(max_pos[i] + 1):
            m = 0
            for k in range(vl):
                m |= bits[p + k]
            masks.append(m)
        lane_bits.append(bits)
        veh_masks.append(masks)

    row_base = exit_row * width
    exit_corridor_masks: List[int] = []
    for px in range(width - plen + 1):
        m = 0
        for c in range(px + plen, width):
            m |= 1 << (row_base + c)
        exit_corridor_masks.append(m)

    # Static impossibility checks on the exit corridor
    if obs_mask & exit_corridor_masks[init_pos[player_idx]]:
        return None
    for i in range(n):
        if i != player_idx and is_horiz[i] and v_fixed[i] == exit_row:
            if init_pos[i] >= init_pos[player_idx]:
                return None

    # Precompute escape masks clear_masks[i][blocked_coord][pos] = (neg_mask, pos_mask).
    # -1 indicates that escaping in that direction is permanently blocked by a wall or obstacle.
    clear_masks: List[Dict[int, Dict[int, Tuple[int, int]]]] = []
    for i in range(n):
        vl = v_lens[i]
        dim = dims[i]
        bits = lane_bits[i]
        cm_i: Dict[int, Dict[int, Tuple[int, int]]] = {}
        for bc in range(dim):
            by_pv: Dict[int, Tuple[int, int]] = {}
            lo_pv = max(0, bc - vl + 1)
            hi_pv = min(dim - vl, bc)
            for pv in range(lo_pv, hi_pv + 1):
                if bc >= vl:
                    nm = 0
                    for c in range(bc - vl, pv):
                        nm |= bits[c]
                    if nm & obs_mask:
                        nm = -1
                else:
                    nm = -1

                if bc + 1 + vl <= dim:
                    pm = 0
                    for c in range(pv + vl, bc + 1 + vl):
                        pm |= bits[c]
                    if pm & obs_mask:
                        pm = -1
                else:
                    pm = -1

                by_pv[pv] = (nm, pm)
            cm_i[bc] = by_pv
        clear_masks.append(cm_i)

    # Precompute vehicles whose lanes intersect each vehicle's lane
    intersecting: List[List[Tuple[int, int, List[int], bool, int]]] = [[] for _ in range(n)]
    for i in range(n):
        for j in range(n):
            if j == i:
                continue
            if is_horiz[i] != is_horiz[j]:
                cx = v_fixed[j] if is_horiz[i] else v_fixed[i]
                cy = v_fixed[i] if is_horiz[i] else v_fixed[j]
                cross_bit = 1 << (cy * width + cx)
                intersecting[i].append((j, shifts[j], veh_masks[j], True, cross_bit))
            elif v_fixed[i] == v_fixed[j]:
                intersecting[i].append((j, shifts[j], veh_masks[j], False, 0))

    vert_exit_blockers = [
        (i, shifts[i], v_fixed[i], exit_row - v_lens[i] + 1, exit_row)
        for i in range(n)
        if not is_horiz[i]
    ]

    init_state = 0
    init_occ = obs_mask
    for i in range(n):
        init_state |= init_pos[i] << shifts[i]
        init_occ |= veh_masks[i][init_pos[i]]

    def heuristic(state: int, occ: int) -> int:
        px = (state >> p_shift) & pos_mask
        if (occ & exit_corridor_masks[px]) == 0:
            return 1

        px_end = px + plen
        must_bit = 1 << player_idx
        count = 1
        chain_queue: List[Tuple[int, int]] = []
        for idx, sh, col, lo_pv, hi_pv in vert_exit_blockers:
            if col >= px_end:
                pv = (state >> sh) & pos_mask
                if lo_pv <= pv <= hi_pv:
                    must_bit |= 1 << idx
                    count += 1
                    chain_queue.append((idx, exit_row))

        # Phase 1: Expand all mandatory single-escape dependencies before evaluating OR clauses
        or_candidates: List[Tuple[int, int]] = []
        qi = 0
        while qi < len(chain_queue):
            vi, bc = chain_queue[qi]
            qi += 1
            pv = (state >> shifts[vi]) & pos_mask
            nm, pm = clear_masks[vi][bc][pv]
            if nm == -1 and pm == -1:
                return -1  # Statically deadlocked

            neg_blocked = nm == -1 or bool(occ & nm)
            pos_blocked = pm == -1 or bool(occ & pm)
            if not neg_blocked or not pos_blocked:
                continue

            if nm == -1 or pm == -1:
                req_mask = pm if nm == -1 else nm
                for j, shj, mj, is_perp, cross_bit in intersecting[vi]:
                    if is_perp:
                        if not (cross_bit & req_mask):
                            continue
                        if not (mj[(state >> shj) & pos_mask] & cross_bit):
                            continue
                    elif not (mj[(state >> shj) & pos_mask] & req_mask):
                        continue
                    jb = 1 << j
                    if not (must_bit & jb):
                        must_bit |= jb
                        count += 1
                        if is_perp:
                            chain_queue.append((j, v_fixed[vi]))
            else:
                or_candidates.append((vi, nm | pm))

        # Phase 2: Add +1 for each pairwise-disjoint 2-sided blocker set outside must_bit
        or_used = must_bit
        or_extra = 0
        for vi, both_m in or_candidates:
            clause_bits = 0
            already_covered = False
            for j, shj, mj, is_perp, cross_bit in intersecting[vi]:
                if is_perp:
                    if not (cross_bit & both_m):
                        continue
                    if not (mj[(state >> shj) & pos_mask] & cross_bit):
                        continue
                elif not (mj[(state >> shj) & pos_mask] & both_m):
                    continue
                jb = 1 << j
                if or_used & jb:
                    already_covered = True
                    break
                clause_bits |= jb
            if not already_covered and clause_bits:
                or_extra += 1
                or_used |= clause_bits

        return count + or_extra

    h0 = heuristic(init_state, init_occ)
    if h0 < 0 or (max_moves is not None and h0 > max_moves):
        return None
    if h0 == 1:
        path = [(player_idx, init_pos[player_idx], width - plen)] if return_path else []
        return (1, path)

    buckets: List[List[Tuple[int, int, int]]] = [[] for _ in range(max(64, h0 + 16))]
    buckets[h0].append((0, init_state, init_occ))
    g_score: Dict[int, int] = {init_state: 0}
    parent: Optional[Dict[int, Optional[Tuple[int, Tuple[int, int, int]]]]] = (
        {init_state: None} if return_path else None
    )

    expanded = 0
    f_cur = h0
    max_f = h0

    while f_cur <= max_f:
        bucket = buckets[f_cur]
        if not bucket:
            f_cur += 1
            continue

        g, state, occ = bucket.pop()
        if g > g_score[state]:
            continue

        px = (state >> p_shift) & pos_mask
        if (occ & exit_corridor_masks[px]) == 0:
            total_moves = g + 1
            if not return_path or parent is None:
                return (total_moves, [])
            moves_list: List[Tuple[int, int, int]] = [(player_idx, px, width - plen)]
            cur = state
            while True:
                entry = parent[cur]
                if entry is None:
                    break
                prev, mv = entry
                moves_list.append(mv)
                cur = prev
            moves_list.reverse()
            return (total_moves, moves_list)

        expanded += 1
        if expanded > max_states:
            return None

        ng = g + 1
        for i in range(n):
            sh = shifts[i]
            pos = (state >> sh) & pos_mask
            vl = v_lens[i]
            bits = lane_bits[i]
            masks = veh_masks[i]
            occ_without_i = occ ^ masks[pos]
            base_state = state ^ (pos << sh)

            # Slide negatively (Left / Up)
            p = pos - 1
            while p >= 0 and not (occ_without_i & bits[p]):
                ns = base_state | (p << sh)
                prev_g = g_score.get(ns)
                if prev_g is None or ng < prev_g:
                    nocc = occ_without_i | masks[p]
                    h = heuristic(ns, nocc)
                    if h >= 0:
                        nf = ng + h
                        if max_moves is None or nf <= max_moves:
                            g_score[ns] = ng
                            if parent is not None:
                                parent[ns] = (state, (i, pos, p))
                            if nf >= len(buckets):
                                buckets.extend([] for _ in range(nf - len(buckets) + 16))
                            buckets[nf].append((ng, ns, nocc))
                            if nf > max_f:
                                max_f = nf
                            if nf < f_cur:
                                f_cur = nf
                p -= 1

            # Slide positively (Right / Down)
            mp = max_pos[i]
            p = pos + 1
            while p <= mp and not (occ_without_i & bits[p + vl - 1]):
                ns = base_state | (p << sh)
                prev_g = g_score.get(ns)
                if prev_g is None or ng < prev_g:
                    nocc = occ_without_i | masks[p]
                    h = heuristic(ns, nocc)
                    if h >= 0:
                        nf = ng + h
                        if max_moves is None or nf <= max_moves:
                            g_score[ns] = ng
                            if parent is not None:
                                parent[ns] = (state, (i, pos, p))
                            if nf >= len(buckets):
                                buckets.extend([] for _ in range(nf - len(buckets) + 16))
                            buckets[nf].append((ng, ns, nocc))
                            if nf > max_f:
                                max_f = nf
                            if nf < f_cur:
                                f_cur = nf
                p += 1

    return None


def solve_puzzle(
    width: int,
    height: int,
    exit_row: int,
    vehicles: List[Vehicle],
    obstacles: Optional[List[Obstacle]] = None,
    max_states: int = 50000,
) -> Optional[int]:
    """
    Exact A* solver for sliding-block puzzles.
    Returns the exact minimum moves to get the player car to the exit gate,
    or None if unsolvable / state limit exceeded.
    """
    result = _solve_with_path(
        width,
        height,
        exit_row,
        vehicles,
        obstacles=obstacles,
        max_states=max_states,
        return_path=False,
    )
    return result[0] if result is not None else None


class ConstraintGenerator:
    """
    Constraint Placement + Solution-Guided Construction with Exact A* Verification.
    Builds interlocking vehicle/obstacle configurations and guarantees exact par_moves.
    """

    def __init__(
        self,
        width: int,
        height: int,
        exit_row: int,
        min_vehicles: Optional[int] = None,
        max_vehicles: Optional[int] = None,
    ):
        self.width = width
        self.height = height
        self.exit_row = exit_row

        if width <= 6:
            self.min_vehicles = min_vehicles or 4
            self.max_vehicles = max_vehicles or 11
            self.max_obstacles = 1
            self.max_exit_blockers = 2
            self.allowed_lengths = [2, 3]
        elif width <= 8:
            self.min_vehicles = min_vehicles or 6
            self.max_vehicles = max_vehicles or 15
            self.max_obstacles = 2
            self.max_exit_blockers = 3
            self.allowed_lengths = [2, 3, 4]
        else:
            self.min_vehicles = min_vehicles or 8
            self.max_vehicles = max_vehicles or 19
            self.max_obstacles = 4
            self.max_exit_blockers = 3
            self.allowed_lengths = [2, 3, 4]

    def _is_free(
        self,
        occupied: Set[Tuple[int, int]],
        x: int,
        y: int,
        length: int,
        orientation: str,
    ) -> bool:
        if orientation == "horizontal":
            if x < 0 or x + length > self.width or y < 0 or y >= self.height:
                return False
            return not any((x + i, y) in occupied for i in range(length))
        if x < 0 or x >= self.width or y < 0 or y + length > self.height:
            return False
        return not any((x, y + i) in occupied for i in range(length))

    def _occupy(
        self,
        occupied: Set[Tuple[int, int]],
        x: int,
        y: int,
        length: int,
        orientation: str,
    ) -> None:
        if orientation == "horizontal":
            for i in range(length):
                occupied.add((x + i, y))
        else:
            for i in range(length):
                occupied.add((x, y + i))

    def _pick_kind(self, length: int) -> str:
        kinds = VEHICLE_KINDS_BY_LENGTH.get(length, ["car_sedan_blue"])
        return random.choice(kinds)

    def _place_random_obstacles(
        self,
        occupied: Set[Tuple[int, int]],
        obstacles: List[Obstacle],
        count: int,
    ) -> None:
        for _ in range(count):
            for _ in range(20):
                ox = random.randint(0, self.width - 1)
                oy = random.randint(0, self.height - 1)
                if oy == self.exit_row:
                    continue
                if (ox, oy) not in occupied:
                    obstacles.append(
                        Obstacle(
                            x=ox,
                            y=oy,
                            width=1,
                            height=1,
                            kind=random.choice(OBSTACLE_KINDS),
                        )
                    )
                    occupied.add((ox, oy))
                    break

    def _place_direct_blockers(
        self,
        occupied: Set[Tuple[int, int]],
        vehicles: List[Vehicle],
        player: Vehicle,
        num_blockers: int,
    ) -> None:
        blocker_cols = list(range(player.x + player.length, self.width))
        random.shuffle(blocker_cols)
        for col in blocker_cols[: min(num_blockers, len(blocker_cols))]:
            possible_lens = [
                length for length in self.allowed_lengths if length <= self.height
            ]
            random.shuffle(possible_lens)
            for vlen in possible_lens:
                min_y = max(0, self.exit_row - vlen + 1)
                max_y = min(self.height - vlen, self.exit_row)
                valid_ys = [
                    y
                    for y in range(min_y, max_y + 1)
                    if self._is_free(occupied, col, y, vlen, "vertical")
                ]
                if valid_ys:
                    v = Vehicle(
                        kind=self._pick_kind(vlen),
                        x=col,
                        y=random.choice(valid_ys),
                        length=vlen,
                        orientation="vertical",
                    )
                    self._occupy(occupied, v.x, v.y, v.length, v.orientation)
                    vehicles.append(v)
                    break

    def _place_secondary_blockers(
        self,
        occupied: Set[Tuple[int, int]],
        vehicles: List[Vehicle],
    ) -> None:
        verticals = [v for v in vehicles if v.orientation == "vertical"]
        for vert in verticals:
            fits_above = self.exit_row >= vert.length
            fits_below = self.exit_row + 1 + vert.length <= self.height
            if fits_above and fits_below:
                # On larger grids where the blocker can escape either way, try blocking both sides
                sides = ["top", "bottom"]
                random.shuffle(sides)
            else:
                sides = [random.choice(["top", "bottom"])]

            for side in sides:
                cy = (vert.y - 1) if side == "top" else (vert.y + vert.length)
                if 0 <= cy < self.height and cy != self.exit_row:
                    vlen = random.choice(self.allowed_lengths)
                    min_x = max(0, vert.x - vlen + 1)
                    max_x = min(self.width - vlen, vert.x)
                    valid_xs = [
                        x
                        for x in range(min_x, max_x + 1)
                        if self._is_free(occupied, x, cy, vlen, "horizontal")
                    ]
                    if valid_xs:
                        v = Vehicle(
                            kind=self._pick_kind(vlen),
                            x=random.choice(valid_xs),
                            y=cy,
                            length=vlen,
                            orientation="horizontal",
                        )
                        self._occupy(occupied, v.x, v.y, v.length, v.orientation)
                        vehicles.append(v)

    def _path_traversed_cells(
        self,
        vehicles: List[Vehicle],
        path: List[Tuple[int, int, int]],
    ) -> List[Tuple[int, int, int]]:
        """Collects grid cells swept by vehicles along the optimal solution path."""
        cells: List[Tuple[int, int, int]] = []
        for idx, old_p, new_p in path:
            v = vehicles[idx]
            lo = min(old_p, new_p)
            hi = max(old_p, new_p) + v.length - 1
            if v.orientation == "horizontal":
                for cx in range(lo, hi + 1):
                    cells.append((cx, v.y, idx))
            else:
                for cy in range(lo, hi + 1):
                    cells.append((v.x, cy, idx))
        return cells

    def _build_seed_board(
        self,
        target_moves: int,
    ) -> Optional[Tuple[List[Vehicle], List[Obstacle], Set[Tuple[int, int]]]]:
        occupied: Set[Tuple[int, int]] = set()
        vehicles: List[Vehicle] = []
        obstacles: List[Obstacle] = []

        max_player_x = max(0, self.width - 4)
        if self.width >= 10 and target_moves >= 8:
            max_player_x = min(max_player_x, 4)
        player = Vehicle(
            kind="player_red",
            x=random.randint(0, max_player_x),
            y=self.exit_row,
            length=2,
            orientation="horizontal",
            is_player=True,
        )
        self._occupy(occupied, player.x, player.y, player.length, player.orientation)
        vehicles.append(player)

        # Leave room for guided obstacle placement on larger boards
        if self.width <= 6:
            init_obs = random.choice([0, 1])
            blocker_choices = [1, 2]
        elif self.width <= 8:
            init_obs = random.choice([0, 1])
            blocker_choices = [1, 2] if target_moves <= 6 else [2, 3]
        else:
            init_obs = random.choice([1, 2])
            blocker_choices = [1, 2] if target_moves <= 6 else [2, 3]

        self._place_random_obstacles(occupied, obstacles, init_obs)
        self._place_direct_blockers(
            occupied, vehicles, player, random.choice(blocker_choices)
        )
        if len(vehicles) == 1:
            return None

        return vehicles, obstacles, occupied

    def _generate_guided(
        self,
        needed_moves: Set[int],
        max_target: int,
    ) -> Optional[Tuple[List[Vehicle], List[Obstacle], int]]:
        """
        Builds a puzzle targeting a needed difficulty (capped at `max_target`) by starting
        from a minimal solvable seed and placing blocking vehicles/obstacles directly
        onto cells traversed by the current optimal solution path.
        """
        # Bias toward the hardest remaining difficulty; if a climb stalls earlier on
        # another needed difficulty, still return that valid level rather than discarding it.
        target_moves = (
            max(needed_moves)
            if random.random() < 0.5
            else random.choice(tuple(needed_moves))
        )
        seed = self._build_seed_board(target_moves)
        if seed is None:
            return None
        vehicles, obstacles, occupied = seed

        res = _solve_with_path(
            self.width,
            self.height,
            self.exit_row,
            vehicles,
            obstacles=obstacles,
            max_states=2500,
            return_path=True,
            max_moves=max_target,
        )
        if res is None:
            return None
        cur_moves, cur_path = res

        vehicle_cap = random.randint(
            max(self.min_vehicles, self.max_vehicles - 4), self.max_vehicles
        )
        sideways_cap = max(self.min_vehicles, vehicle_cap - 3)
        stagnant = 0

        player = vehicles[0]
        exit_blocker_count = sum(
            1
            for v in vehicles[1:]
            if v.orientation == "vertical"
            and v.x >= player.x + player.length
            and v.y <= self.exit_row < v.y + v.length
        )

        while cur_moves < target_moves and len(vehicles) < vehicle_cap and stagnant < 5:
            allow_more_exit_blockers = exit_blocker_count < self.max_exit_blockers
            seen_cells: Set[Tuple[int, int, int]] = set()
            candidate_cells: List[Tuple[int, int, int]] = []
            for cell in self._path_traversed_cells(vehicles, cur_path):
                if (cell[0], cell[1]) in occupied or cell in seen_cells:
                    continue
                if not allow_more_exit_blockers and cell[2] == 0 and cell[1] == self.exit_row:
                    continue
                seen_cells.add(cell)
                candidate_cells.append(cell)
            if not candidate_cells:
                break

            climb_budget = 2000 if cur_moves < 9 else 3500
            improved = False
            for _ in range(6):
                cx, cy, blocked_idx = random.choice(candidate_cells)

                # Occasionally place a static obstacle to pin one escape direction
                if (
                    len(obstacles) < self.max_obstacles
                    and cy != self.exit_row
                    and random.random() < 0.22
                ):
                    new_obs = Obstacle(
                        x=cx,
                        y=cy,
                        width=1,
                        height=1,
                        kind=random.choice(OBSTACLE_KINDS),
                    )
                    trial_obs = obstacles + [new_obs]
                    trial_res = _solve_with_path(
                        self.width,
                        self.height,
                        self.exit_row,
                        vehicles,
                        obstacles=trial_obs,
                        max_states=climb_budget,
                        return_path=True,
                        max_moves=max_target,
                    )
                    if trial_res is not None and trial_res[0] <= max_target:
                        new_moves, new_path = trial_res
                        if new_moves > cur_moves:
                            obstacles = trial_obs
                            occupied.add((cx, cy))
                            cur_moves, cur_path = new_moves, new_path
                            improved = True
                            stagnant = 0
                            break
                        if new_moves == cur_moves and random.random() < 0.3:
                            obstacles = trial_obs
                            occupied.add((cx, cy))
                            cur_moves, cur_path = new_moves, new_path
                            improved = True
                            break
                    continue

                blocked_orient = vehicles[blocked_idx].orientation
                orient = (
                    "vertical" if blocked_orient == "horizontal" else "horizontal"
                )
                if random.random() < 0.15:
                    orient = blocked_orient

                vlen = random.choice(self.allowed_lengths)
                placements: List[Tuple[int, int]] = []
                if orient == "horizontal":
                    if cy == self.exit_row:
                        continue
                    for x in range(
                        max(0, cx - vlen + 1), min(self.width - vlen, cx) + 1
                    ):
                        if self._is_free(occupied, x, cy, vlen, "horizontal"):
                            placements.append((x, cy))
                else:
                    for y in range(
                        max(0, cy - vlen + 1), min(self.height - vlen, cy) + 1
                    ):
                        if (
                            not allow_more_exit_blockers
                            and cx >= player.x + player.length
                            and y <= self.exit_row < y + vlen
                        ):
                            continue
                        if self._is_free(occupied, cx, y, vlen, "vertical"):
                            placements.append((cx, y))

                if not placements:
                    continue

                nx, ny = random.choice(placements)
                new_veh = Vehicle(
                    kind=self._pick_kind(vlen),
                    x=nx,
                    y=ny,
                    length=vlen,
                    orientation=orient,
                )
                trial_vehs = vehicles + [new_veh]
                trial_res = _solve_with_path(
                    self.width,
                    self.height,
                    self.exit_row,
                    trial_vehs,
                    obstacles=obstacles,
                    max_states=climb_budget,
                    return_path=True,
                    max_moves=max_target,
                )
                if trial_res is not None and trial_res[0] <= max_target:
                    new_moves, new_path = trial_res
                    if new_moves > cur_moves:
                        vehicles = trial_vehs
                        self._occupy(occupied, nx, ny, vlen, orient)
                        if (
                            orient == "vertical"
                            and nx >= player.x + player.length
                            and ny <= self.exit_row < ny + vlen
                        ):
                            exit_blocker_count += 1
                        cur_moves, cur_path = new_moves, new_path
                        improved = True
                        stagnant = 0
                        break
                    if (
                        new_moves == cur_moves
                        and len(vehicles) < sideways_cap
                        and random.random() < 0.3
                    ):
                        vehicles = trial_vehs
                        self._occupy(occupied, nx, ny, vlen, orient)
                        if (
                            orient == "vertical"
                            and nx >= player.x + player.length
                            and ny <= self.exit_row < ny + vlen
                        ):
                            exit_blocker_count += 1
                        cur_moves, cur_path = new_moves, new_path
                        improved = True
                        break

            if not improved:
                stagnant += 1

        if cur_moves not in needed_moves:
            return None
        return vehicles, obstacles, cur_moves

    def generate_single_attempt(
        self,
    ) -> Optional[Tuple[List[Vehicle], List[Obstacle], int]]:
        occupied: Set[Tuple[int, int]] = set()
        vehicles: List[Vehicle] = []
        obstacles: List[Obstacle] = []

        max_player_x = max(0, self.width - 4)
        player = Vehicle(
            kind="player_red",
            x=random.randint(0, max_player_x),
            y=self.exit_row,
            length=2,
            orientation="horizontal",
            is_player=True,
        )
        self._occupy(occupied, player.x, player.y, player.length, player.orientation)
        vehicles.append(player)

        num_obstacles = random.randint(0, self.max_obstacles)
        self._place_random_obstacles(occupied, obstacles, num_obstacles)

        blocker_choices = [1, 2] if self.width <= 6 else [1, 2, 3]
        self._place_direct_blockers(
            occupied, vehicles, player, random.choice(blocker_choices)
        )
        if len(vehicles) == 1:
            return None

        self._place_secondary_blockers(occupied, vehicles)

        target_total = random.randint(self.min_vehicles, self.max_vehicles)
        attempts = 0
        while len(vehicles) < target_total and attempts < 80:
            attempts += 1
            orient = random.choice(["horizontal", "vertical"])
            vlen = random.choice(self.allowed_lengths)
            if orient == "horizontal":
                rx = random.randint(0, self.width - vlen)
                ry = random.randint(0, self.height - 1)
                if ry == self.exit_row and rx + vlen > player.x:
                    continue
            else:
                rx = random.randint(0, self.width - 1)
                ry = random.randint(0, self.height - vlen)

            if self._is_free(occupied, rx, ry, vlen, orient):
                v = Vehicle(
                    kind=self._pick_kind(vlen),
                    x=rx,
                    y=ry,
                    length=vlen,
                    orientation=orient,
                )
                self._occupy(occupied, rx, ry, vlen, orient)
                vehicles.append(v)

        moves = solve_puzzle(
            self.width,
            self.height,
            self.exit_row,
            vehicles,
            obstacles=obstacles,
            max_states=50000,
        )
        if moves is not None:
            return vehicles, obstacles, moves
        return None


def _level_signature(vehicles: List[dict], obstacles: List[dict]) -> Tuple:
    veh_key = tuple(
        sorted(
            (v["x"], v["y"], v["length"], v["orientation"], bool(v.get("is_player")))
            for v in vehicles
        )
    )
    obs_key = tuple(
        sorted(
            (o["x"], o["y"], o.get("width", 1), o.get("height", 1))
            for o in obstacles
        )
    )
    return (veh_key, obs_key)


def main():
    parser = argparse.ArgumentParser(
        description=(
            "Parking Escape - Level Generator CLI "
            "(Solution-Guided Placement + Exact A* Verification)"
        )
    )
    parser.add_argument(
        "--grid-size",
        type=int,
        default=6,
        choices=[6, 8, 10],
        help="Board grid dimensions (width & height). Default: 6",
    )
    parser.add_argument(
        "--min-moves",
        type=int,
        default=4,
        help="Minimum optimal moves. Default: 4",
    )
    parser.add_argument(
        "--max-moves",
        type=int,
        default=12,
        help="Maximum optimal moves. Default: 12",
    )
    parser.add_argument(
        "--exit-row",
        type=int,
        default=None,
        help="Target exit row (default: height // 2 - 1)",
    )
    parser.add_argument(
        "--count",
        type=int,
        default=1,
        help="Number of levels to generate per difficulty in the range. Default: 1",
    )
    parser.add_argument(
        "--start-id",
        type=int,
        default=None,
        help="Starting integer ID for generated levels. Defaults to auto (1 or max existing id in pack + 1).",
    )
    parser.add_argument(
        "--output-dir",
        "-d",
        type=str,
        default=".",
        help="Output directory for pack_M_dN.json files. Default: current directory",
    )
    parser.add_argument(
        "--seed",
        type=int,
        default=None,
        help="Random seed for deterministic generation",
    )
    parser.add_argument(
        "--max-attempts",
        type=int,
        default=50000,
        help="Maximum candidate attempts across all difficulties. Default: 50000",
    )

    args = parser.parse_args()

    if args.seed is not None:
        random.seed(args.seed)

    grid_size = args.grid_size
    exit_row = args.exit_row if args.exit_row is not None else (grid_size // 2 - 1)

    min_moves = args.min_moves
    max_moves = args.max_moves
    if min_moves > max_moves:
        parser.error("--min-moves cannot be greater than --max-moves")

    output_dir = os.path.abspath(args.output_dir)
    os.makedirs(output_dir, exist_ok=True)

    target_difficulties = list(range(min_moves, max_moves + 1))
    loaded_packs: Dict[int, Tuple[str, List[dict]]] = {}
    seen_signatures: Dict[int, Set[Tuple]] = defaultdict(set)
    generated_counts: Dict[int, int] = defaultdict(int)

    def load_pack(m: int, n: int) -> Tuple[str, List[dict]]:
        filename = f"pack_{m}_d{n}.json"
        filepath = os.path.join(output_dir, filename)
        if os.path.exists(filepath):
            try:
                with open(filepath, "r") as f:
                    data = json.load(f)
                    if isinstance(data, list):
                        for lvl in data:
                            if isinstance(lvl, dict):
                                seen_signatures[n].add(
                                    _level_signature(
                                        lvl.get("vehicles", []),
                                        lvl.get("obstacles", []),
                                    )
                                )
                        return filepath, data
            except Exception as e:
                print(
                    f"Warning: Failed to read existing file '{filepath}': {e}",
                    file=sys.stderr,
                )
        return filepath, []

    def save_pack(filepath: str, levels: List[dict]) -> None:
        with open(filepath, "w") as f:
            json.dump(levels, f, indent=2)
            f.write("\n")

    def add_level_to_pack(
        n: int,
        vehicles: List[Vehicle],
        obstacles: List[Obstacle],
    ) -> Optional[dict]:
        veh_dicts = [v.to_dict() for v in vehicles]
        obs_dicts = [obs.to_dict() for obs in obstacles]
        sig = _level_signature(veh_dicts, obs_dicts)
        if sig in seen_signatures[n]:
            return None

        filepath, levels = loaded_packs[n]
        if args.start_id is not None:
            level_id = args.start_id + generated_counts[n]
        elif levels:
            max_id = max(
                (lvl.get("id", 0) for lvl in levels if isinstance(lvl, dict)),
                default=0,
            )
            level_id = max_id + 1
        else:
            level_id = 1

        level = {
            "id": level_id,
            "width": grid_size,
            "height": grid_size,
            "exit": {
                "side": "right",
                "row": exit_row,
            },
            "vehicles": veh_dicts,
            "par_moves": n,
        }
        if obs_dicts:
            level["obstacles"] = obs_dicts

        levels.append(level)
        seen_signatures[n].add(sig)
        save_pack(filepath, levels)
        generated_counts[n] += 1
        return level

    generator = ConstraintGenerator(
        width=grid_size,
        height=grid_size,
        exit_row=exit_row,
    )

    print(
        f"Generating {args.count} level(s) per difficulty in range [{min_moves}..{max_moves}] "
        f"({grid_size}x{grid_size} grid) into '{output_dir}'...\n",
        file=sys.stderr,
    )

    attempts = 0
    interrupted = False
    try:
        while attempts < args.max_attempts:
            needed = {d for d in target_difficulties if generated_counts[d] < args.count}
            if not needed:
                break

            attempts += 1
            result = generator._generate_guided(needed, max_moves)
            if result is None:
                continue

            vehicles, obstacles, solved_n = result
            if solved_n >= min_moves:
                if solved_n not in loaded_packs:
                    loaded_packs[solved_n] = load_pack(grid_size, solved_n)

                if solved_n > max_moves or generated_counts[solved_n] < args.count:
                    lvl = add_level_to_pack(solved_n, vehicles, obstacles)
                    if lvl is None:
                        continue
                    filename = f"pack_{grid_size}_d{solved_n}.json"
                    bonus_tag = (
                        f" [Bonus > max_moves {max_moves}]"
                        if solved_n > max_moves
                        else ""
                    )
                    count_str = (
                        f"[{generated_counts[solved_n]}/{args.count}]"
                        if solved_n <= max_moves
                        else f"[total: {len(loaded_packs[solved_n][1])}]"
                    )
                    obs_info = (
                        f", {len(obstacles)} obstacles" if obstacles else ""
                    )
                    print(
                        f" -> Solved d{solved_n}{bonus_tag}: Saved level ID {lvl['id']} "
                        f"({len(vehicles)} vehicles{obs_info}) to '{filename}' {count_str}",
                        file=sys.stderr,
                    )
    except KeyboardInterrupt:
        interrupted = True
        print("\nGeneration stopped (interrupted by user).", file=sys.stderr)

    if not interrupted:
        print(
            f"\nCompleted after {attempts} candidate generation attempts.",
            file=sys.stderr,
        )
    else:
        print(
            f"Candidate generation attempts prior to stop: {attempts}.",
            file=sys.stderr,
        )

    print("\nGeneration summary:", file=sys.stderr)
    for n in sorted(loaded_packs.keys()):
        filepath, levels = loaded_packs[n]
        count = generated_counts.get(n, 0)
        if count > 0 or n in target_difficulties:
            bonus_label = " (bonus > max_moves)" if n > max_moves else ""
            print(
                f"  - Difficulty {n:2d} moves: {count} new level(s) saved to "
                f"'{os.path.basename(filepath)}' (total: {len(levels)}){bonus_label}",
                file=sys.stderr,
            )


if __name__ == "__main__":
    main()
