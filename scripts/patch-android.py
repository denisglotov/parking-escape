#!/usr/bin/env python3
"""Patch AndroidManifest.xml and MainActivity.java for Google Play, API 36, and Android TV.

- Declares touchscreen, leanback, and gamepad as optional hardware features and registers
  CATEGORY_LEANBACK_LAUNCHER so the app installs and appears on Android TV / Google TV.
- Expands MainActivity android:configChanges (including keyboard|navigation) so foldables,
  split-screen, remote wake/sleep, controller connect/disconnect, density, and UI mode
  changes resize smoothly without destroying the activity.
- Includes WindowInsets.Type.displayCutout() alongside systemBars() on API 30+ so
  edge-to-edge layouts never place HUD controls under camera notches or punch-holes.
- Routes Android TV remote D-pad, gamepad buttons, and joystick/hat axes to Rust while
  letting system keys (volume, power, home, voice) pass through untouched.
- Forwards Android Back and API 33+ predictive back (OnBackInvokedCallback) to Rust
  as KeyEvent.KEYCODE_BACK (macroquad KeyCode::Back) without double-firing.
- Exposes isAndroidTv() on MainActivity for TV overscan and initial focus detection.
- Recompiles MainActivity.java into build/obj and regenerates classes.dex with min-api 24.
"""

import glob
import os
import subprocess
import sys
import xml.etree.ElementTree as ET

ANDROID_NS = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", ANDROID_NS)

CONFIG_CHANGES = (
    "orientation|keyboard|keyboardHidden|navigation|screenSize|screenLayout"
    "|smallestScreenSize|uiMode|density"
)

OPTIONAL_FEATURES = (
    "android.hardware.touchscreen",
    "android.software.leanback",
    "android.hardware.gamepad",
)

LEANBACK_LAUNCHER_CATEGORY = "android.intent.category.LEANBACK_LAUNCHER"
MAIN_ACTION = "android.intent.action.MAIN"


def android_attr(name: str) -> str:
    return f"{{{ANDROID_NS}}}{name}"


def find_android_home() -> str:
    return os.environ.get("ANDROID_HOME") or "/opt/homebrew/share/android-commandlinetools"


def resolve_tool_path(preferred: str, fallback_pattern: str) -> str:
    if os.path.exists(preferred):
        return preferred
    matches = sorted(glob.glob(fallback_pattern))
    if not matches:
        sys.exit(f"Required Android SDK tool not found: {preferred} (pattern: {fallback_pattern})")
    return matches[-1]


def ensure_optional_feature(root: ET.Element, feature_name: str) -> bool:
    name_key = android_attr("name")
    req_key = android_attr("required")
    for elem in root.findall("uses-feature"):
        if elem.attrib.get(name_key) == feature_name:
            if elem.attrib.get(req_key) != "false":
                elem.attrib[req_key] = "false"
                return True
            return False

    feature_elem = ET.Element("uses-feature", {name_key: feature_name, req_key: "false"})
    # Insert right before <application> so manifest ordering remains tidy
    app_idx = next((i for i, child in enumerate(root) if child.tag == "application"), len(root))
    root.insert(app_idx, feature_elem)
    return True


def patch_manifest(manifest_path: str) -> str:
    tree = ET.parse(manifest_path)
    root = tree.getroot()
    package_name = root.attrib.get("package")
    if not package_name:
        sys.exit(f"Could not read package name from {manifest_path}")

    app = root.find("application")
    if app is None:
        sys.exit(f"Missing <application> element in {manifest_path}")

    changed = False
    for feature_name in OPTIONAL_FEATURES:
        if ensure_optional_feature(root, feature_name):
            changed = True

    name_key = android_attr("name")
    for activity in app.findall("activity"):
        if activity.attrib.get(name_key) != ".MainActivity":
            continue
        if activity.attrib.get(android_attr("configChanges")) != CONFIG_CHANGES:
            activity.attrib[android_attr("configChanges")] = CONFIG_CHANGES
            changed = True

        # Ensure LEANBACK_LAUNCHER category is present on the MAIN launcher intent-filter
        for intent_filter in activity.findall("intent-filter"):
            has_main = any(
                action.attrib.get(name_key) == MAIN_ACTION
                for action in intent_filter.findall("action")
            )
            if not has_main:
                continue
            has_leanback = any(
                cat.attrib.get(name_key) == LEANBACK_LAUNCHER_CATEGORY
                for cat in intent_filter.findall("category")
            )
            if not has_leanback:
                ET.SubElement(intent_filter, "category", {name_key: LEANBACK_LAUNCHER_CATEGORY})
                changed = True

    if changed:
        ET.indent(tree, space="    ")
        tree.write(manifest_path, encoding="utf-8", xml_declaration=True)
        print(f"==> Patched Android TV & configChanges manifest entries in {manifest_path}")

    return package_name


def patch_main_activity(bin_dir: str, package_name: str) -> str:
    main_path = os.path.join(bin_dir, *package_name.split("."), "MainActivity.java")
    if not os.path.isfile(main_path):
        sys.exit(f"Missing generated MainActivity.java: {main_path}")

    with open(main_path, "r", encoding="utf-8") as f:
        source = f.read()

    changed = False

    # 1. Include display cutout insets alongside system bars on API 30+
    old_insets = "insets.getInsets(WindowInsets.Type.systemBars())"
    new_insets = (
        "insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout())"
    )
    if old_insets in source:
        source = source.replace(old_insets, new_insets)
        changed = True

    # 2. Do not swallow system/TV remote keys in QuadSurface.onKey; MainActivity.dispatchKeyEvent
    #    handles game keys explicitly and lets Volume/Power/Home/Back pass through to Android.
    on_key_marker = "/* PARKINGESCAPE_ONKEY_PATCH */"
    if on_key_marker not in source:
        old_on_key = (
            "    @SuppressWarnings(\"deprecation\")\n"
            "    @Override\n"
            "    public boolean onKey(View v, int keyCode, KeyEvent event) {\n"
            "        if (event.getAction() == KeyEvent.ACTION_DOWN && keyCode != 0) {\n"
            "            QuadNative.surfaceOnKeyDown(keyCode);\n"
            "        }\n"
            "\n"
            "        if (event.getAction() == KeyEvent.ACTION_UP && keyCode != 0) {\n"
            "            QuadNative.surfaceOnKeyUp(keyCode);\n"
            "        }\n"
            "\n"
            "        if (event.getAction() == KeyEvent.ACTION_UP || event.getAction() == KeyEvent.ACTION_MULTIPLE) {\n"
            "            int character = event.getUnicodeChar();\n"
            "            if (character == 0) {\n"
            "                String characters = event.getCharacters();\n"
            "                if (characters != null && !characters.isEmpty()) {\n"
            "                    character = characters.charAt(0);\n"
            "                }\n"
            "            }\n"
            "\n"
            "            if (character != 0) {\n"
            "                QuadNative.surfaceOnCharacter(character);\n"
            "            }\n"
            "        }\n"
            "\n"
            "        return true;\n"
            "    }"
        )
        new_on_key = (
            f"    {on_key_marker}\n"
            "    @Override\n"
            "    public boolean onKey(View v, int keyCode, KeyEvent event) {\n"
            "        return false;\n"
            "    }"
        )
        if old_on_key not in source:
            sys.exit("Unexpected MainActivity.java template (missing QuadSurface.onKey)")
        source = source.replace(old_on_key, new_on_key, 1)
        changed = True

    # 3. Forward Android Back / API 33+ predictive back, TV remote & gamepad controls, and TV detection
    marker = "/* PARKINGESCAPE_TV_AND_BACK_PATCH */"
    if marker not in source:
        old_on_create = "QuadNative.activityOnCreate(this);"
        new_on_create = (
            "QuadNative.activityOnCreate(this);\n"
            f"        {marker}\n"
            "        if (Build.VERSION.SDK_INT >= 33) {\n"
            "            backCallbackHandle = Api33Back.register(this);\n"
            "        }"
        )
        if old_on_create not in source:
            sys.exit(f"Unexpected MainActivity.java template (missing {old_on_create})")
        source = source.replace(old_on_create, new_on_create, 1)

        old_on_resume = "QuadNative.activityOnResume();"
        new_on_resume = (
            "QuadNative.activityOnResume();\n"
            "        if (view != null) {\n"
            "            view.requestFocus();\n"
            "        }"
        )
        if old_on_resume not in source:
            sys.exit(f"Unexpected MainActivity.java template (missing {old_on_resume})")
        source = source.replace(old_on_resume, new_on_resume, 1)

        old_on_pause = "QuadNative.activityOnPause();"
        new_on_pause = (
            "releaseJoyKeys();\n"
            "        QuadNative.activityOnPause();"
        )
        if old_on_pause not in source:
            sys.exit(f"Unexpected MainActivity.java template (missing {old_on_pause})")
        source = source.replace(old_on_pause, new_on_pause, 1)

        old_destroy = "QuadNative.activityOnDestroy();"
        new_destroy = (
            "if (Build.VERSION.SDK_INT >= 33 && backCallbackHandle != null) {\n"
            "            Api33Back.unregister(this, backCallbackHandle);\n"
            "            backCallbackHandle = null;\n"
            "        }\n"
            "        QuadNative.activityOnDestroy();"
        )
        if old_destroy not in source:
            sys.exit(f"Unexpected MainActivity.java template (missing {old_destroy})")
        source = source.replace(old_destroy, new_destroy, 1)

        old_back = (
            "    @Override\n"
            "    public void onBackPressed() {\n"
            '        Log.w("SAPP", "onBackPressed");\n'
            "\n"
            "        // TODO: here is the place to handle request_quit/order_quit/cancel_quit\n"
            "\n"
            "        super.onBackPressed();\n"
            "    }"
        )
        new_back = (
            "    private Object backCallbackHandle;\n"
            "    private boolean joyLeft;\n"
            "    private boolean joyRight;\n"
            "    private boolean joyUp;\n"
            "    private boolean joyDown;\n"
            "\n"
            "    private static final class Api33Back {\n"
            "        static Object register(final Activity activity) {\n"
            "            android.window.OnBackInvokedCallback cb = new android.window.OnBackInvokedCallback() {\n"
            "                @Override\n"
            "                public void onBackInvoked() {\n"
            "                    dispatchBackKey();\n"
            "                }\n"
            "            };\n"
            "            activity.getOnBackInvokedDispatcher().registerOnBackInvokedCallback(\n"
            "                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, cb\n"
            "            );\n"
            "            return cb;\n"
            "        }\n"
            "\n"
            "        static void unregister(final Activity activity, Object handle) {\n"
            "            activity.getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback(\n"
            "                    (android.window.OnBackInvokedCallback) handle\n"
            "            );\n"
            "        }\n"
            "    }\n"
            "\n"
            "    public boolean isAndroidTv() {\n"
            "        int uiMode = getResources().getConfiguration().uiMode & Configuration.UI_MODE_TYPE_MASK;\n"
            "        if (uiMode == Configuration.UI_MODE_TYPE_TELEVISION) {\n"
            "            return true;\n"
            "        }\n"
            "        android.content.pm.PackageManager pm = getPackageManager();\n"
            "        return pm != null && pm.hasSystemFeature(android.content.pm.PackageManager.FEATURE_LEANBACK);\n"
            "    }\n"
            "\n"
            "    private static int mapGameKeyCode(int keyCode) {\n"
            "        switch (keyCode) {\n"
            "            case KeyEvent.KEYCODE_DPAD_UP:\n"
            "            case KeyEvent.KEYCODE_DPAD_DOWN:\n"
            "            case KeyEvent.KEYCODE_DPAD_LEFT:\n"
            "            case KeyEvent.KEYCODE_DPAD_RIGHT:\n"
            "            case KeyEvent.KEYCODE_DPAD_CENTER:\n"
            "            case KeyEvent.KEYCODE_ENTER:\n"
            "            case KeyEvent.KEYCODE_NUMPAD_ENTER:\n"
            "            case KeyEvent.KEYCODE_SPACE:\n"
            "            case KeyEvent.KEYCODE_ESCAPE:\n"
            "            case KeyEvent.KEYCODE_TAB:\n"
            "            case KeyEvent.KEYCODE_MENU:\n"
            "            case KeyEvent.KEYCODE_DEL:\n"
            "            case KeyEvent.KEYCODE_PAGE_UP:\n"
            "            case KeyEvent.KEYCODE_PAGE_DOWN:\n"
            "            case KeyEvent.KEYCODE_W:\n"
            "            case KeyEvent.KEYCODE_A:\n"
            "            case KeyEvent.KEYCODE_S:\n"
            "            case KeyEvent.KEYCODE_D:\n"
            "            case KeyEvent.KEYCODE_Q:\n"
            "            case KeyEvent.KEYCODE_E:\n"
            "            case KeyEvent.KEYCODE_R:\n"
            "            case KeyEvent.KEYCODE_U:\n"
            "            case KeyEvent.KEYCODE_Z:\n"
            "            case KeyEvent.KEYCODE_M:\n"
            "                return keyCode;\n"
            "            case KeyEvent.KEYCODE_BUTTON_A:\n"
            "                return KeyEvent.KEYCODE_DPAD_CENTER;\n"
            "            case KeyEvent.KEYCODE_BUTTON_B:\n"
            "                return KeyEvent.KEYCODE_ESCAPE;\n"
            "            case KeyEvent.KEYCODE_BUTTON_X:\n"
            "            case KeyEvent.KEYCODE_MEDIA_REWIND:\n"
            "                return KeyEvent.KEYCODE_Z;\n"
            "            case KeyEvent.KEYCODE_BUTTON_Y:\n"
            "                return KeyEvent.KEYCODE_R;\n"
            "            case KeyEvent.KEYCODE_BUTTON_L1:\n"
            "            case KeyEvent.KEYCODE_MEDIA_PREVIOUS:\n"
            "                return KeyEvent.KEYCODE_PAGE_UP;\n"
            "            case KeyEvent.KEYCODE_BUTTON_R1:\n"
            "            case KeyEvent.KEYCODE_MEDIA_NEXT:\n"
            "                return KeyEvent.KEYCODE_PAGE_DOWN;\n"
            "            case KeyEvent.KEYCODE_BUTTON_START:\n"
            "            case KeyEvent.KEYCODE_BUTTON_SELECT:\n"
            "                return KeyEvent.KEYCODE_MENU;\n"
            "            default:\n"
            "                return 0;\n"
            "        }\n"
            "    }\n"
            "\n"
            "    @Override\n"
            "    public boolean dispatchKeyEvent(KeyEvent event) {\n"
            "        int mapped = mapGameKeyCode(event.getKeyCode());\n"
            "        if (mapped != 0) {\n"
            "            int action = event.getAction();\n"
            "            if (action == KeyEvent.ACTION_DOWN) {\n"
            "                if (event.getRepeatCount() == 0) {\n"
            "                    QuadNative.surfaceOnKeyDown(mapped);\n"
            "                }\n"
            "                return true;\n"
            "            } else if (action == KeyEvent.ACTION_UP) {\n"
            "                QuadNative.surfaceOnKeyUp(mapped);\n"
            "                return true;\n"
            "            }\n"
            "        }\n"
            "        return super.dispatchKeyEvent(event);\n"
            "    }\n"
            "\n"
            "    private static void syncJoyKey(boolean wasDown, boolean isDown, int keyCode) {\n"
            "        if (isDown && !wasDown) {\n"
            "            QuadNative.surfaceOnKeyDown(keyCode);\n"
            "        } else if (!isDown && wasDown) {\n"
            "            QuadNative.surfaceOnKeyUp(keyCode);\n"
            "        }\n"
            "    }\n"
            "\n"
            "    private void releaseJoyKeys() {\n"
            "        syncJoyKey(joyLeft, false, KeyEvent.KEYCODE_DPAD_LEFT);\n"
            "        syncJoyKey(joyRight, false, KeyEvent.KEYCODE_DPAD_RIGHT);\n"
            "        syncJoyKey(joyUp, false, KeyEvent.KEYCODE_DPAD_UP);\n"
            "        syncJoyKey(joyDown, false, KeyEvent.KEYCODE_DPAD_DOWN);\n"
            "        joyLeft = false;\n"
            "        joyRight = false;\n"
            "        joyUp = false;\n"
            "        joyDown = false;\n"
            "    }\n"
            "\n"
            "    @Override\n"
            "    public boolean onGenericMotionEvent(MotionEvent event) {\n"
            "        int source = event.getSource();\n"
            "        boolean isJoystick =\n"
            "                (source & android.view.InputDevice.SOURCE_JOYSTICK) == android.view.InputDevice.SOURCE_JOYSTICK\n"
            "                || (source & android.view.InputDevice.SOURCE_DPAD) == android.view.InputDevice.SOURCE_DPAD;\n"
            "        if (isJoystick && event.getAction() == MotionEvent.ACTION_MOVE) {\n"
            "            float hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X);\n"
            "            float hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y);\n"
            "            float axisX = Math.abs(hatX) > 0.5f ? hatX : event.getAxisValue(MotionEvent.AXIS_X);\n"
            "            float axisY = Math.abs(hatY) > 0.5f ? hatY : event.getAxisValue(MotionEvent.AXIS_Y);\n"
            "\n"
            "            boolean nextLeft = false;\n"
            "            boolean nextRight = false;\n"
            "            boolean nextUp = false;\n"
            "            boolean nextDown = false;\n"
            "            float absX = Math.abs(axisX);\n"
            "            float absY = Math.abs(axisY);\n"
            "            if (absX > 0.5f || absY > 0.5f) {\n"
            "                if (absX >= absY) {\n"
            "                    nextLeft = axisX < -0.5f;\n"
            "                    nextRight = axisX > 0.5f;\n"
            "                } else {\n"
            "                    nextUp = axisY < -0.5f;\n"
            "                    nextDown = axisY > 0.5f;\n"
            "                }\n"
            "            }\n"
            "\n"
            "            syncJoyKey(joyLeft, nextLeft, KeyEvent.KEYCODE_DPAD_LEFT);\n"
            "            syncJoyKey(joyRight, nextRight, KeyEvent.KEYCODE_DPAD_RIGHT);\n"
            "            syncJoyKey(joyUp, nextUp, KeyEvent.KEYCODE_DPAD_UP);\n"
            "            syncJoyKey(joyDown, nextDown, KeyEvent.KEYCODE_DPAD_DOWN);\n"
            "            joyLeft = nextLeft;\n"
            "            joyRight = nextRight;\n"
            "            joyUp = nextUp;\n"
            "            joyDown = nextDown;\n"
            "            return true;\n"
            "        }\n"
            "        return super.onGenericMotionEvent(event);\n"
            "    }\n"
            "\n"
            "    @Override\n"
            "    public void onWindowFocusChanged(boolean hasFocus) {\n"
            "        super.onWindowFocusChanged(hasFocus);\n"
            "        if (hasFocus && view != null) {\n"
            "            view.requestFocus();\n"
            "        }\n"
            "    }\n"
            "\n"
            "    private static void dispatchBackKey() {\n"
            "        QuadNative.surfaceOnKeyDown(KeyEvent.KEYCODE_BACK);\n"
            "        QuadNative.surfaceOnKeyUp(KeyEvent.KEYCODE_BACK);\n"
            "    }\n"
            "\n"
            "    @Override\n"
            "    public void onBackPressed() {\n"
            "        dispatchBackKey();\n"
            "    }"
        )
        if old_back not in source:
            sys.exit("Unexpected MainActivity.java template (missing onBackPressed)")
        source = source.replace(old_back, new_back, 1)
        changed = True

    if changed:
        with open(main_path, "w", encoding="utf-8") as f:
            f.write(source)
        print(f"==> Patched cutout insets, Android TV input, and predictive back into {main_path}")

    return main_path


def compile_main_activity(bin_dir: str, main_activity_src: str) -> None:
    android_home = find_android_home()
    android_jar = resolve_tool_path(
        os.path.join(android_home, "platforms", "android-36", "android.jar"),
        os.path.join(android_home, "platforms", "android-*", "android.jar"),
    )
    d8_cmd = resolve_tool_path(
        os.path.join(android_home, "build-tools", "36.0.0", "d8"),
        os.path.join(android_home, "build-tools", "*", "d8"),
    )

    obj_dir = os.path.join(bin_dir, "build", "obj")
    if not os.path.isdir(obj_dir):
        sys.exit(f"Missing build/obj directory: {obj_dir}")

    subprocess.run(
        [
            "javac",
            "--release",
            "8",
            "-cp",
            f"{android_jar}:{obj_dir}",
            "-d",
            obj_dir,
            main_activity_src,
        ],
        check=True,
    )

    class_files = sorted(glob.glob(os.path.join(obj_dir, "**", "*.class"), recursive=True))
    subprocess.run(
        [d8_cmd, "--min-api", "24", "--lib", android_jar, "--output", bin_dir] + class_files,
        check=True,
    )
    print(f"==> Compiled patched MainActivity and updated {os.path.join(bin_dir, 'classes.dex')}")


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit("Usage: patch-android.py <path-to-android-bin-dir>")

    bin_dir = os.path.abspath(sys.argv[1])
    manifest_path = os.path.join(bin_dir, "AndroidManifest.xml")
    if not os.path.isfile(manifest_path):
        sys.exit(f"AndroidManifest.xml not found in {bin_dir}")

    package_name = patch_manifest(manifest_path)
    main_activity_src = patch_main_activity(bin_dir, package_name)
    compile_main_activity(bin_dir, main_activity_src)


if __name__ == "__main__":
    main()
