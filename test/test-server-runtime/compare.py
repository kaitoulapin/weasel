"""Replay real legacy named-pipe traffic without touching the installed IME.

Run from the repository root. Both executables must be built for the same
architecture, with rime.dll and WinSparkle.dll beside them. The test uses a
synthetic Rime profile and a fresh per-run pipe/mutex/registry namespace.
"""
from pathlib import Path
import argparse
import ctypes as c
import ctypes.wintypes as w
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import tempfile
import time
import uuid
import winreg

def capture_notices(Client, p, K, dir, prefix, clients, records):
    """Capture only the verified notification rectangle on a controlled backdrop."""
    U = c.WinDLL('user32', use_last_error=True)
    U.SetProcessDPIAware()
    U.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, c.c_int, c.c_int, c.c_int, c.c_int, w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID]
    U.CreateWindowExW.restype = w.HWND
    U.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
    U.UpdateWindow.argtypes = [w.HWND]
    U.DestroyWindow.argtypes = [w.HWND]
    K.GetModuleHandleW.argtypes = [w.LPCWSTR]
    K.GetModuleHandleW.restype = w.HMODULE
    backdrop = U.CreateWindowExW(134217864, 'STATIC', '', 2415919108, 250, 280, 200, 200, None, None, K.GetModuleHandleW(None), None)
    assert backdrop, c.get_last_error()
    try:
        assert U.SetWindowPos(backdrop, c.c_void_p(-1), 250, 280, 200, 200, 16 | 64)
        U.UpdateWindow(backdrop)
        U.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
        U.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
        U.IsWindowVisible.argtypes = [w.HWND]
        U.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
        CB = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        U.EnumWindows.argtypes = [CB, w.LPARAM]

        def popup():
            found = []

            @CB
            def visit(hwnd, lp):
                pid = w.DWORD()
                U.GetWindowThreadProcessId(hwnd, c.byref(pid))
                cls = c.create_unicode_buffer(256)
                U.GetClassNameW(hwnd, cls, 256)
                if pid.value == p.pid and cls.value == 'WeaselPanel' and U.IsWindowVisible(hwnd):
                    rc = w.RECT()
                    U.GetWindowRect(hwnd, c.byref(rc))
                    found.append((rc.left, rc.top, rc.right, rc.bottom))
                return True
            U.EnumWindows(visit, 0)
            return found
        q = Client(p.pid)
        clients.append(q)
        q.sid = q.cmd(2, sid=0, body='action=session\nsession.client_app=fixture.exe\nsession.client_type=tsf\n.\n')[0]
        q.cmd(6)
        q.cmd(8, 24 << 24 | 300 << 12 | 300)
        U.FindWindowW.argtypes = [w.LPCWSTR, w.LPCWSTR]
        U.FindWindowW.restype = w.HWND
        U.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
        U.SendMessageW.restype = w.LPARAM
        service = U.FindWindowW(prefix + 'IPCWindow_1.0', prefix + 'IPCWindow_1.0')
        assert service
        owner = w.DWORD()
        U.GetWindowThreadProcessId(service, c.byref(owner))
        assert owner.value == p.pid
        for label, code in [('ascii', 40013), ('chinese', 40014)]:
            print('request', label, U.SendMessageW(service, 273, code, q.sid), flush=True)
            until = time.monotonic() + 3
            while not popup() and time.monotonic() < until:
                time.sleep(0.03)
            time.sleep(0.25)
            rects = popup()
            print(label, rects, flush=True)
            assert len(rects) == 1, rects
            rect = rects[0]
            G = c.WinDLL('gdi32', use_last_error=True)
            U.GetDC.argtypes = [w.HWND]
            U.GetDC.restype = w.HDC
            U.ReleaseDC.argtypes = [w.HWND, w.HDC]
            G.CreateCompatibleDC.argtypes = [w.HDC]
            G.CreateCompatibleDC.restype = w.HDC
            G.CreateCompatibleBitmap.argtypes = [w.HDC, c.c_int, c.c_int]
            G.CreateCompatibleBitmap.restype = w.HBITMAP
            G.SelectObject.argtypes = [w.HDC, w.HANDLE]
            G.SelectObject.restype = w.HANDLE
            G.BitBlt.argtypes = [w.HDC, c.c_int, c.c_int, c.c_int, c.c_int, w.HDC, c.c_int, c.c_int, w.DWORD]
            G.GetDIBits.argtypes = [w.HDC, w.HBITMAP, w.UINT, w.UINT, w.LPVOID, w.LPVOID, w.UINT]
            G.DeleteObject.argtypes = [w.HANDLE]
            G.DeleteDC.argtypes = [w.HDC]
            x, y, r, b = rect
            width, height = (r - x, b - y)
            assert 250 <= x < r <= 450 and 280 <= y < b <= 480, rect
            screen = U.GetDC(None)
            dc = G.CreateCompatibleDC(screen)
            bitmap = G.CreateCompatibleBitmap(screen, width, height)
            old = G.SelectObject(dc, bitmap)
            try:
                assert G.BitBlt(dc, 0, 0, width, height, screen, x, y, 1087111200)
                G.SelectObject(dc, old)
                info = c.create_string_buffer(struct.pack('<IiiHHIIiiII', 40, width, -height, 1, 32, 0, width * height * 4, 0, 0, 0, 0))
                pixels = c.create_string_buffer(width * height * 4)
                assert G.GetDIBits(dc, bitmap, 0, height, pixels, info, 0) == height
                (dir / (label + '.bmp')).write_bytes(struct.pack('<2sIHHI', b'BM', 54 + len(pixels), 0, 0, 54) + info.raw[:40] + pixels.raw)
            finally:
                G.DeleteObject(bitmap)
                G.DeleteDC(dc)
                U.ReleaseDC(None, screen)
            rgb = b''.join((pixels.raw[i:i + 3] for i in range(0, len(pixels.raw), 4)))
            records.append([label, rect, [width, height], hashlib.sha256(rgb).hexdigest()])
            time.sleep(4.6)
            assert not popup(), popup()
    finally:
        U.DestroyWindow(backdrop)
    q.cmd(3)

def check_renderer_lifecycle(Client, p, K, directory, endpoint, clients):
    """Exercise actual hot reload and process exit in the isolated namespace."""
    def wait_pipe(present):
        deadline = time.monotonic() + 15
        while bool(K.WaitNamedPipeW(endpoint, 0)) != present:
            assert p.poll() is None, p.returncode
            assert time.monotonic() < deadline, (present, endpoint)
            time.sleep(0.025)

    def no_pipe():
        for _ in range(20):
            assert not K.WaitNamedPipeW(endpoint, 0), 'disabled renderer endpoint exists'
            time.sleep(0.025)

    no_pipe()
    # Runtime now recompiles source on reload, not the derived cache.
    config = directory / 'data/rabbit.yaml'
    original = config.read_text(encoding='utf-8')
    enabled, count = re.subn(r'(?m)^(\s*independent_rendering:\s*)false\b', r'\g<1>true', original)
    assert count == 1, count
    K.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    K.OpenProcess.restype = w.HANDLE
    K.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
    K.WaitForSingleObject.restype = w.DWORD
    q = Client(p.pid)
    clients.append(q)
    for cycle in range(3):
        config.write_text(enabled, encoding='utf-8')
        # Default Rabbit config selects D2D CPU-first (mode 9).
        assert q.cmd(17, 9, sid=0)[0] == 1, 'enable reload not acknowledged'
        wait_pipe(True)
        handle = K.CreateFileW(endpoint, 3221225472, 0, None, 3, 0, None)
        assert handle not in (None, c.c_void_p(-1).value), c.get_last_error()
        try:
            pid = w.ULONG()
            assert K.GetNamedPipeServerProcessId(handle, c.byref(pid))
            child = K.OpenProcess(0x100000, False, pid.value)  # SYNCHRONIZE only
            assert child
        finally:
            K.CloseHandle(handle)
        try:
            config.write_text(original, encoding='utf-8')
            assert q.cmd(17, 0, sid=0)[0] == 1, 'disable reload not acknowledged'
            assert K.WaitForSingleObject(child, 15000) == 0, 'Renderer child did not exit'
            wait_pipe(False)
            no_pipe()
        finally:
            K.CloseHandle(child)
        print(f'actual renderer lifecycle cycle {cycle + 1}: enabled and exited', flush=True)
    clients.pop().close()


def replay(repo, server, data, work, phase, prefix, registry, notices, logging_mode=None, renderer_lifecycle=None):
    """Create an isolated test instance, then exercise its own pipe and HWND."""
    dir = work / phase
    dir.mkdir(parents=True)
    bin = server.parent
    for name in ['rime.dll', 'WinSparkle.dll']:
        shutil.copy2(bin / name, dir / name)
    patches = [('WeaselNamedPipe', prefix + 'NamedPipe'), ('(WEASEL)Furandōru-Sukāretto-', '(' + prefix.upper() + ')Furandōru-Sukāretto-'), ('WeaselIPCWindow_1.0', prefix + 'IPCWindow_1.0'), ('Software\\Rime\\Weasel', registry), ('WeaselDeployerMutex', prefix + 'DeployerMutex'), ('rabbit-render-v1-', 'rabbit-' + prefix + '-v1-')]
    src = server.read_bytes()
    exe = src
    # Only patch equal-length identifiers in the disposable executable copy.
    for a, b in patches:
        n = 0
        for enc in ['utf-8', 'utf-16-le']:
            x, y = (a.encode(enc), b.encode(enc))
            assert len(x) == len(y), (a, b)
            n += exe.count(x)
            exe = exe.replace(x, y)
            assert not x in exe
        assert n > 0 or a.startswith('rabbit-render'), (a, n)
    (dir / 'WeaselServer.exe').write_bytes(exe)
    endpoint = None
    if renderer_lifecycle is not None and phase == 'candidate':
        # The renderer uses the same per-session namespace as this Server;
        # rename the pipe in its disposable copy, not in the installed IME.
        raw = renderer_lifecycle.read_bytes()
        for encoding in ('utf-8', 'utf-16-le'):
            old = 'rabbit-render-v1-'.encode(encoding)
            new = ('rabbit-' + prefix + '-v1-').encode(encoding)
            assert len(old) == len(new)
            raw = raw.replace(old, new)
        renderer = dir / 'weasel-renderer.exe'
        renderer.write_bytes(raw)
        endpoint = subprocess.check_output([str(renderer), '--endpoint'], creationflags=134217728).decode().strip()
        assert 'rabbit-' + prefix + '-v1-' in endpoint, endpoint
    for d in ['data', 'profile/Rime', 'local', 'temp']:
        (dir / d).mkdir(parents=True)
    log_dir = dir / 'temp/rime.weasel/rabbit-logs'
    if logging_mode == 'unavailable':
        log_dir.parent.mkdir()
        log_dir.write_bytes(b'isolated log directory obstruction')
    fixture = (repo / 'test/test-engine/fixture.h').read_text(encoding='utf-8')
    for name, contents in zip(['default.yaml', 'fixture.schema.yaml', 'fixture.dict.yaml'], re.findall('R"yaml\\((.*?)\\)yaml"', fixture, re.S)):
        if notices:
            contents = contents.replace('show_notifications: false', 'show_notifications: [schema, ascii_mode]')
        (dir / 'data' / name).write_text(contents, encoding='utf-8')
    shutil.copy2(data, dir / 'data/weasel.yaml')
    if renderer_lifecycle is not None:
        defaults = (repo / 'output/data/rabbit.yaml').read_text(encoding='utf-8')
        if phase == 'baseline':
            # Old executables require the original explicit layer entry.
            defaults = (
                '__include: build/.rabbit/weasel-base.custom:/\n'
                + defaults.replace('rabbit_defaults_format: overlay\n', '')
                + '\n__patch:\n  - weasel.custom:/patch?\n  - rabbit.custom:/patch?\n'
            )
        (dir / 'data/rabbit.yaml').write_text(defaults, encoding='utf-8')
    custom = "patch:\n      style/display_tray_icon: false\n      style/inline_preedit: true\n      style/preedit_type: preview_all\n      style/label_format: '[%s] %%'\n      style/color_scheme: aqua\n      style/color_scheme_dark: aqua\n      show_notifications: false\n    "
    if notices:
        custom = custom.replace('show_notifications: false', 'show_notifications: [schema, ascii_mode]\n      show_notifications_time: 4500\n      style/ascii_tip_follow_cursor: false')
    (dir / 'profile/Rime/weasel.custom.yaml').write_text(custom, encoding='utf-8')
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry + '\\Updates') as k:
        winreg.SetValueEx(k, 'CheckForUpdates', 0, winreg.REG_SZ, '0')
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, registry) as k:
        winreg.SetValueEx(k, 'RimeUserDir', 0, winreg.REG_SZ, str(dir / 'profile/Rime'))
    K = c.WinDLL('kernel32', use_last_error=True)
    A = c.WinDLL('advapi32', use_last_error=True)
    name = c.create_unicode_buffer(257)
    n = w.DWORD(257)
    assert A.GetUserNameW(name, c.byref(n))
    pipe = '\\\\.\\pipe\\' + name.value + '\\' + prefix + 'NamedPipe'
    K.WaitNamedPipeW.argtypes = [w.LPCWSTR, w.DWORD]
    K.WaitNamedPipeW.restype = w.BOOL
    K.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE]
    K.CreateFileW.restype = w.HANDLE
    K.SetNamedPipeHandleState.argtypes = [w.HANDLE, c.POINTER(w.DWORD), w.LPVOID, w.LPVOID]
    K.GetNamedPipeServerProcessId.argtypes = [w.HANDLE, c.POINTER(w.ULONG)]
    K.WriteFile.argtypes = [w.HANDLE, w.LPCVOID, w.DWORD, c.POINTER(w.DWORD), w.LPVOID]
    K.ReadFile.argtypes = [w.HANDLE, w.LPVOID, w.DWORD, c.POINTER(w.DWORD), w.LPVOID]
    K.CloseHandle.argtypes = [w.HANDLE]
    assert not K.WaitNamedPipeW(pipe, 0)

    class Client:

        def __init__(self, pid):
            self.h = K.CreateFileW(pipe, 3221225472, 0, None, 3, 0, None)
            assert self.h not in (None, c.c_void_p(-1).value), c.get_last_error()
            got = w.ULONG()
            assert K.GetNamedPipeServerProcessId(self.h, c.byref(got)) and got.value == pid
            mode = w.DWORD(2)
            assert K.SetNamedPipeHandleState(self.h, c.byref(mode), None, None)
            self.sid = 0

        def cmd(self, i, par=0, sid=None, body=''):
            raw = struct.pack('<III', 32768 + i, par, self.sid if sid is None else sid) + body.encode('utf-16-le')
            n = w.DWORD()
            assert K.WriteFile(self.h, raw, len(raw), c.byref(n), None) and n.value == len(raw)
            b = c.create_string_buffer(65540)
            n = w.DWORD()
            assert K.ReadFile(self.h, b, len(b), c.byref(n), None), c.get_last_error()
            return (struct.unpack_from('<I', b.raw)[0], b.raw[4:n.value].hex())

        def close(self):
            K.CloseHandle(self.h)
    records = []

    def record(label, result, session=False):
        ack, body = result
        if session:
            assert ack
            ack = 'session'
        records.append([label, ack, body])
        return result[0]
    env = dict(os.environ, APPDATA=str(dir / 'profile'), LOCALAPPDATA=str(dir / 'local'), TEMP=str(dir / 'temp'), TMP=str(dir / 'temp'))
    p = subprocess.Popen([str(dir / 'WeaselServer.exe')], cwd=dir, env=env, creationflags=134217728)
    clients = []
    try:
        deadline = time.monotonic() + 60
        while not K.WaitNamedPipeW(pipe, 100):
            assert p.poll() is None, p.returncode
            assert time.monotonic() < deadline
            time.sleep(0.02)
        if endpoint is not None:
            check_renderer_lifecycle(Client, p, K, dir, endpoint, clients)
        if notices:
            capture_notices(Client, p, K, dir, prefix, clients, records)
            q = clients.pop()
            q.cmd(5, sid=0)
            q.close()
            assert p.wait(20) == 0
        else:
            for app in ['fixture.exe', 'CMD.EXE']:
                q = Client(p.pid)
                clients.append(q)
                q.sid = record(app + ' start', q.cmd(2, sid=0, body='action=session\nsession.client_app=' + app + '\nsession.client_type=tsf\n.\n'), True)
                assert q.cmd(1)[0] == q.sid
                record(app + ' focus', q.cmd(6))
                record(app + ' position', q.cmd(8, 24 << 24 | 300 << 12 | 300))
                for i, key in enumerate(['y', 'i', 65307, 'y', 'i', ' ', 'n', 'i', 65307]):
                    record(app + ' key ' + str(i), q.cmd(4, ord(key) if isinstance(key, str) else key))
            q = clients[0]
            for cmd, par in [(4, ord('y')), (4, ord('i')), (15, 1), (16, 0), (14, 0), (11, 0), (12, 0), (7, 0)]:
                record('session command ' + str(cmd), q.cmd(cmd, par))
            for q in clients:
                record('end', q.cmd(3))
                q.close()
            clients = []
            q = Client(p.pid)
            clients.append(q)
            record('maintenance start', q.cmd(9))
            record('maintenance finish', q.cmd(10))
            q.sid = record('restart session', q.cmd(2, sid=0, body='action=session\nsession.client_app=fixture.exe\nsession.client_type=tsf\n.\n'), True)
            record('restart key', q.cmd(4, ord('y')))
            record('end restart', q.cmd(3))
            record('shutdown', q.cmd(5, sid=0))
            q.close()
            clients = []
            assert p.wait(20) == 0
    finally:
        for q in clients:
            q.close()
        if p.poll() is None:
            p.terminate()
            p.wait(10)
    if not notices:
        assert any(('ctx.cand=' in bytes.fromhex(body).decode('utf-16-le', errors='replace') for _, _, body in records))
    if logging_mode == 'required':
        logs = sorted(log_dir.glob('server-*.log'))
        assert len(logs) == 1, logs
        text = logs[0].read_text(encoding='utf-8')
        assert 'logging initialized' in text and 'component="updates"' in text, text
        assert 'pid=' in text and 'session=' in text, text
        assert not (log_dir.parent / 'update-check.log').exists()
        assert all(file.stat().st_size <= 1024 * 1024 for file in log_dir.glob('*.log*'))
        print('real application log verified:', logs[0], logs[0].stat().st_size, 'bytes', flush=True)
    elif logging_mode == 'unavailable':
        assert log_dir.read_bytes() == b'isolated log directory obstruction'
        print('unavailable logger did not block input or alter obstruction', flush=True)
    result = {'source_sha256': hashlib.sha256(src).hexdigest(), 'responses': records}
    (work / (phase + '.json')).write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(phase, len(records), 'notices captured' if notices else 'wire replies captured', flush=True)
    return records

def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('baseline', type=Path)
    cli.add_argument('candidate', type=Path)
    cli.add_argument('--data', type=Path, default=Path('output/data/weasel.yaml'))
    cli.add_argument('--notices', action='store_true', help='Compare actual notice windows against a temporary black background (interactive desktop required)')
    cli.add_argument('--logging', choices=['required', 'unavailable'], help='Verify the candidate real logger or simulate an unavailable log directory')
    cli.add_argument('--renderer-lifecycle', type=Path, help='Verify the candidate actual Renderer exits and restarts through config hot reload')
    args = cli.parse_args()
    repo = Path.cwd()
    root = repo / 'build' / 'server-runtime-ab'
    root.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix='run-', dir=root))
    prefix = 'W' + uuid.uuid4().hex[:5]
    registry = 'Software\\Rime' + '\\' + prefix
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, registry):
            raise RuntimeError('Isolated test registry namespace already exists')
    except FileNotFoundError:
        pass
    try:
        old = replay(repo, args.baseline.resolve(), args.data.resolve(), work, 'baseline', prefix, registry, args.notices, renderer_lifecycle=args.renderer_lifecycle)
        new = replay(repo, args.candidate.resolve(), args.data.resolve(), work, 'candidate', prefix, registry, args.notices, args.logging, args.renderer_lifecycle)
        assert old == new, [(a[0], a[1], b[1]) for a, b in zip(old, new) if a != b]
        print('All notice geometry and pixels identical:' if args.notices else 'All wire replies identical:', work)
    finally:
        # The key is unique to this test, never the actual IME configuration.
        for name in (registry + '\\Updates', registry):
            try:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, name)
            except FileNotFoundError:
                pass
if __name__ == '__main__':
    main()
