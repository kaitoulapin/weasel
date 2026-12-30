"""Exercise the real WinSparkle DLL with localhost data and no installer execution.

The child runs on an isolated Windows desktop using the server manifest. A
test-only callback consumes downloaded bytes rather than launching programs.
No Weasel preferences, installed binaries or production keys are modified.
"""

import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import ctypes as c
from ctypes import wintypes as w
import http.server
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
import winreg
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("appcast", ROOT / "update" / "generate-appcast.py")
appcast = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(appcast)
PAYLOAD = b"Rabbit WinSparkle test data. Not an executable.\n"
CALLBACK = c.CFUNCTYPE(None)
RUN_CALLBACK = c.CFUNCTYPE(c.c_int, c.c_wchar_p)
SHUTDOWN_CALLBACK = c.CFUNCTYPE(c.c_int)


def installer_startup_show():
    """Use the actual installer's post-install server launch policy."""
    script = (ROOT / "installer/install.iss").read_text(encoding="utf-8")
    matches = re.findall(
        r"ExecAsOriginalUser\(AddBackslash\(Root\)\s*\+\s*'WeaselServer\.exe',\s*'',\s*Root,\s*(SW_\w+),",
        script,
    )
    if len(matches) != 1 or matches[0] not in ("SW_HIDE", "SW_SHOWNORMAL"):
        raise RuntimeError(f"unexpected installer server startup policy: {matches}")
    return {"SW_HIDE": 0, "SW_SHOWNORMAL": 1}[matches[0]]


def wait_for_visible_dialog():
    """Check the SDK's real top-level HWND, not just its network callback."""
    user = c.WinDLL("user32", use_last_error=True)
    enum_callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user.EnumWindows.argtypes = [enum_callback, w.LPARAM]
    user.EnumWindows.restype = w.BOOL
    user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
    user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
    user.IsWindowVisible.argtypes = [w.HWND]
    user.IsWindowVisible.restype = w.BOOL
    visible = False

    @enum_callback
    def inspect(hwnd, _):
        nonlocal visible
        pid = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(pid))
        if pid.value == os.getpid():
            title = c.create_unicode_buffer(256)
            user.GetWindowTextW(hwnd, title, len(title))
            if title.value == "Software Update" and user.IsWindowVisible(hwnd):
                visible = True
        return True

    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if not user.EnumWindows(inspect, 0):
            raise c.WinError(c.get_last_error())
        if visible:
            return True
        time.sleep(0.05)
    return False


def child(dll, url, key, current, mode, registry, result, require_visible_dialog=False):
    sdk = c.CDLL(str(dll.resolve()))
    callbacks = []
    completed = threading.Event()
    events = []

    def bind(name, argtypes, restype=None):
        function = getattr(sdk, "win_sparkle_" + name)
        function.argtypes = argtypes
        function.restype = restype
        return function

    def record(event, terminal=False):
        events.append(event)
        if terminal:
            completed.set()

    def callback(name, action):
        cb = CALLBACK(action)
        callbacks.append(cb)
        bind(name, [CALLBACK])(cb)

    def run_installer(path):
        # Return handled (1) unconditionally: the SDK must never execute the
        # payload. The only accepted test bytes are this exact inert fixture.
        record("verified" if Path(path).read_bytes() == PAYLOAD else "wrong-payload", True)
        return 1

    bind("set_registry_path", [c.c_char_p])(registry.encode("ascii"))
    bind("set_automatic_check_for_updates", [c.c_int])(0)
    bind("set_langid", [c.c_ushort])(0x409)
    bind("set_app_details", [c.c_wchar_p] * 3)("Rabbit tests", "Rabbit update test", current)
    bind("set_app_build_version", [c.c_wchar_p])(current)
    bind("set_appcast_url", [c.c_char_p])(url.encode("ascii"))
    if bind("set_eddsa_public_key", [c.c_char_p], c.c_int)(key.encode("ascii")) != 1:
        raise RuntimeError("SDK rejected the Ed25519 public key")
    callback("set_did_find_update_callback", lambda: record("found", mode in ("portable", "manual")))
    callback("set_did_not_find_update_callback", lambda: record("not-found", True))
    callback("set_error_callback", lambda: record("error", True))
    callback("set_shutdown_request_callback", lambda: record("shutdown"))
    can_shutdown = SHUTDOWN_CALLBACK(lambda: 1)
    installer = RUN_CALLBACK(run_installer)
    callbacks.extend([can_shutdown, installer])
    bind("set_can_shutdown_callback", [SHUTDOWN_CALLBACK])(can_shutdown)
    bind("set_user_run_installer_callback", [RUN_CALLBACK])(installer)
    bind("init", [])()
    try:
        check = {
            "portable": "check_update_without_ui",
            "manual": "check_update_with_ui",
            "installer": "check_update_with_ui_and_install",
        }[mode]
        bind(check, [])()
        if not completed.wait(25):
            events.append("timeout")
        if require_visible_dialog:
            events.append("dialog-visible" if wait_for_visible_dialog() else "dialog-hidden-or-missing")
        result.write_text(json.dumps(events), encoding="utf-8")
    finally:
        bind("cleanup", [])()


class StartupInfo(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("lpReserved", w.LPWSTR), ("lpDesktop", w.LPWSTR),
        ("lpTitle", w.LPWSTR), ("dwX", w.DWORD), ("dwY", w.DWORD),
        ("dwXSize", w.DWORD), ("dwYSize", w.DWORD), ("dwXCountChars", w.DWORD),
        ("dwYCountChars", w.DWORD), ("dwFillAttribute", w.DWORD), ("dwFlags", w.DWORD),
        ("wShowWindow", w.WORD), ("cbReserved2", w.WORD), ("lpReserved2", c.c_void_p),
        ("hStdInput", w.HANDLE), ("hStdOutput", w.HANDLE), ("hStdError", w.HANDLE),
    ]


class ProcessInfo(c.Structure):
    _fields_ = [("hProcess", w.HANDLE), ("hThread", w.HANDLE),
                ("dwProcessId", w.DWORD), ("dwThreadId", w.DWORD)]


def manifest_python(server, root):
    """Run the SDK under the actual linked server manifest, not Python's."""
    mt = shutil.which("mt.exe")
    if mt is None:
        sdk_bin = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
        candidates = sorted(sdk_bin.glob("10.*/x64/mt.exe"),
                            key=lambda p: tuple(map(int, p.parent.parent.name.split("."))),
                            reverse=True)
        if not candidates:
            raise RuntimeError("Windows SDK manifest tool not found")
        mt = str(candidates[0])
    manifest = root / "server.manifest"
    host = root / "python.exe"
    # WinSparkle lives in a GUI process. A console-subsystem Python host
    # does not have the same STARTF_USESHOWWINDOW semantics.
    shutil.copy2(Path(sys.executable).with_name("pythonw.exe"), host)
    subprocess.run([mt, "-nologo", f"-inputresource:{server.resolve()};#1",
                    f"-out:{manifest}"], check=True)
    subprocess.run([mt, "-nologo", "-manifest", str(manifest),
                    f"-outputresource:{host};#1"], check=True)
    return host


def isolated_child(args, host, startup_show=None):
    user = c.WinDLL("user32", use_last_error=True)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    user.CreateDesktopW.argtypes = [w.LPCWSTR, w.LPCWSTR, c.c_void_p, w.DWORD, w.DWORD, c.c_void_p]
    user.CreateDesktopW.restype = w.HANDLE
    user.CloseDesktop.argtypes = [w.HANDLE]
    user.CloseDesktop.restype = w.BOOL
    kernel.CreateProcessW.argtypes = [w.LPCWSTR, w.LPWSTR, c.c_void_p, c.c_void_p, w.BOOL,
                                      w.DWORD, c.c_void_p, w.LPCWSTR,
                                      c.POINTER(StartupInfo), c.POINTER(ProcessInfo)]
    kernel.CreateProcessW.restype = w.BOOL
    kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
    kernel.WaitForSingleObject.restype = w.DWORD
    kernel.GetExitCodeProcess.argtypes = [w.HANDLE, c.POINTER(w.DWORD)]
    kernel.GetExitCodeProcess.restype = w.BOOL
    kernel.TerminateProcess.argtypes = [w.HANDLE, w.UINT]
    kernel.CloseHandle.argtypes = [w.HANDLE]
    name = "RabbitUpdateTest-" + uuid.uuid4().hex
    desktop = user.CreateDesktopW(name, None, None, 0, 0x1FF, None)
    if not desktop:
        raise c.WinError(c.get_last_error())
    info = ProcessInfo()
    startup = StartupInfo()
    startup.cb = c.sizeof(startup)
    startup.lpDesktop = name
    if startup_show is not None:
        startup.dwFlags = 1  # STARTF_USESHOWWINDOW
        startup.wShowWindow = startup_show
    cmdline = c.create_unicode_buffer(subprocess.list2cmdline([str(host), "-B", str(Path(__file__).resolve()), *args]))
    # The temporary executable uses the original Python installation's DLLs and
    # standard library; no change to the user's environment or Python install.
    env = dict(os.environ)
    env["PYTHONHOME"] = sys.base_prefix
    env["PATH"] = str(Path(sys.executable).parent) + os.pathsep + env["PATH"]
    block = c.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(
        env.items(), key=lambda pair: pair[0].upper())) + "\0\0")
    try:
        if not kernel.CreateProcessW(None, cmdline, None, None, False, 0x08000400,
                                     block, None, c.byref(startup), c.byref(info)):
            raise c.WinError(c.get_last_error())
        try:
            if kernel.WaitForSingleObject(info.hProcess, 40_000) != 0:
                kernel.TerminateProcess(info.hProcess, 1)
                kernel.WaitForSingleObject(info.hProcess, 5_000)
                raise TimeoutError("isolated WinSparkle child did not exit")
            code = w.DWORD()
            if not kernel.GetExitCodeProcess(info.hProcess, c.byref(code)):
                raise c.WinError(c.get_last_error())
            if code.value:
                raise RuntimeError(f"isolated WinSparkle child failed: {code.value}")
        finally:
            kernel.CloseHandle(info.hThread)
            kernel.CloseHandle(info.hProcess)
    finally:
        user.CloseDesktop(desktop)


def test(dll, openssl, server):
    with tempfile.TemporaryDirectory(prefix="rabbit-update-sdk-") as tmp:
        root = Path(tmp)
        host = manifest_python(server, root)
        key = root / "key.pem"
        subprocess.run([openssl, "genpkey", "-algorithm", "ED25519", "-out", key], check=True)
        der = subprocess.check_output([openssl, "pkey", "-in", key, "-pubout", "-outform", "DER"])
        pub = base64.b64encode(der[len(appcast.SPKI_PREFIX):]).decode("ascii")
        signer = appcast.Signer(openssl, key, root, pub)
        payload = root / "weasel-x64-0.18.0.372.91e5be06-origin-installer.exe"
        payload.write_bytes(PAYLOAD)
        sig = signer.sign(payload)
        content = {}
        requests = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                requests.append(self.path)
                body = content.get(self.path, b"Rabbit SDK test")
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass

        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            base = f"http://127.0.0.1:{server.server_port}"
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                from datetime import datetime, timezone
                _, body = appcast.make_feed(
                    "latest", "0.18.0.372", "0.18.0.372 Nightly", ("x64", "classic", "origin"),
                    "installer", payload, sig, datetime.now(timezone.utc),
                )
                xml = ET.fromstring(body)
                enclosure = xml.find("channel/item/enclosure")
                download = "/payload.exe"
                enclosure.set("url", base + download)
                xml.find("channel/item/" + appcast.sparkle("releaseNotesLink")).text = base + "/notes"
                content[download] = PAYLOAD

                def run(name, feed_xml, current, mode, expect, downloaded, require_visible_dialog=False):
                    feed_path = f"/{name}.xml"
                    content[feed_path] = ET.tostring(feed_xml, encoding="utf-8", xml_declaration=True)
                    result = root / f"{name}.json"
                    registry = "Software\\RabbitIME\\UpdateTests\\" + uuid.uuid4().hex
                    requests.clear()
                    try:
                        args = ["--child", "--dll", str(dll), "--url", base + feed_path,
                                "--public-key", pub, "--current", current, "--mode", mode,
                                "--registry", registry, "--result", str(result)]
                        if require_visible_dialog:
                            args.append("--require-visible-dialog")
                        isolated_child(args, host, installer_startup_show() if require_visible_dialog else None)
                        events = json.loads(result.read_text(encoding="utf-8"))
                        assert expect in events, (name, events, requests)
                        if require_visible_dialog:
                            assert "dialog-visible" in events, (name, events)
                        assert (download in requests) == downloaded, (name, requests)
                        if expect != "verified":
                            assert "verified" not in events, (name, events)
                        print(f"{name}: {events}, downloaded={downloaded}")
                    finally:
                        try:
                            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry)
                        except FileNotFoundError:
                            pass

                run("manual-found", xml, "0.18.0.371", "manual", "found", False, require_visible_dialog=True)
                run("manual-current", xml, "0.18.0.372", "manual", "not-found", False, require_visible_dialog=True)
                minimum = xml.find("channel/item/" + appcast.sparkle("minimumSystemVersion"))
                supported = minimum.text
                minimum.text = "99.0.0"
                run("unsupported-os", xml, "0.18.0.371", "manual", "not-found", False)
                minimum.text = supported
                run("signed", xml, "0.18.0.371", "installer", "verified", True)
                content[download] = PAYLOAD + b"tampered"
                run("tampered", xml, "0.18.0.371", "installer", "error", True)
                content[download] = PAYLOAD
                run("same-version", xml, "0.18.0.372", "installer", "not-found", False)
                run("newer-installed", xml, "0.18.0.373", "installer", "not-found", False)
                enclosure.set(appcast.sparkle("os"), "windows-arm64")
                run("other-arch", xml, "0.18.0.371", "installer", "not-found", False)
                enclosure.set(appcast.sparkle("os"), "windows-x64")
                enclosure.attrib.pop(appcast.sparkle("edSignature"))
                run("missing-signature", xml, "0.18.0.371", "installer", "error", True)
                item = xml.find("channel/item")
                item.remove(enclosure)
                ET.SubElement(item, "link").text = base + download
                run("portable-info-only", xml, "0.18.0.371", "portable", "found", False)
            finally:
                server.shutdown()
                thread.join()


def live_check(dll, server, url, current):
    """Manual check only, using the public feed and a deliberately old build."""
    with tempfile.TemporaryDirectory(prefix="rabbit-update-live-") as tmp:
        root = Path(tmp)
        host = manifest_python(server, root)
        result = root / "result.json"
        registry = "Software\\RabbitIME\\UpdateTests\\" + uuid.uuid4().hex
        key = (ROOT / "update/eddsa-public-key.txt").read_text().strip()
        try:
            isolated_child(["--child", "--dll", str(dll), "--url", url,
                            "--public-key", key, "--current", current, "--mode", "manual",
                            "--registry", registry, "--result", str(result)], host)
            events = json.loads(result.read_text(encoding="utf-8"))
            print(f"live {current} -> {url}: {events}")
            assert "found" in events and "verified" not in events, events
        finally:
            try:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, registry)
            except FileNotFoundError:
                pass


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dll", type=Path, required=True)
    parser.add_argument("--openssl", default="openssl")
    parser.add_argument("--server", type=Path, default=ROOT / "output/WeaselServer.exe")
    parser.add_argument("--live-feed")
    parser.add_argument("--child", action="store_true")
    parser.add_argument("--require-visible-dialog", action="store_true")
    parser.add_argument("--url")
    parser.add_argument("--public-key")
    parser.add_argument("--current")
    parser.add_argument("--mode")
    parser.add_argument("--registry")
    parser.add_argument("--result", type=Path)
    args = parser.parse_args()
    if args.child:
        # Exercise the same SDK owner-thread arrangement used by Rabbit.
        # Future.result() also propagates native fixture failures to the child.
        with ThreadPoolExecutor(max_workers=1, thread_name_prefix="updater-owner") as worker:
            worker.submit(
                child, args.dll, args.url, args.public_key, args.current,
                args.mode, args.registry, args.result, args.require_visible_dialog,
            ).result()
    elif args.live_feed:
        if not args.current:
            parser.error("--live-feed requires --current")
        live_check(args.dll.resolve(), args.server, args.live_feed, args.current)
    else:
        test(args.dll.resolve(), args.openssl, args.server)
