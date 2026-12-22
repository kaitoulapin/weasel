// Unicode shortcut inspection for the installer integration test.
// Keep this compatible with Windows PowerShell 5.1's Add-Type compiler.
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class WeaselPath {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern uint GetLongPathName(string shortPath, StringBuilder longPath, uint size);
    public static string LongPath(string path) {
        var buffer = new StringBuilder(32768);
        uint length = GetLongPathName(path, buffer, (uint)buffer.Capacity);
        if (length == 0 || length >= buffer.Capacity)
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return buffer.ToString();
    }
}

[ComImport, Guid("00021401-0000-0000-C000-000000000046")]
internal class ShellLinkClass {}

[ComImport, Guid("000214F9-0000-0000-C000-000000000046"),
 InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IShellLinkW {
    void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file,
                 int count, IntPtr findData, uint flags);
    void GetIDList(out IntPtr pidl);
    void SetIDList(IntPtr pidl);
    void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder description, int count);
    void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string description);
    void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder directory, int count);
    void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string directory);
    void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder arguments, int count);
    void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string arguments);
    void GetHotkey(out short hotkey);
    void SetHotkey(short hotkey);
    void GetShowCmd(out int command);
    void SetShowCmd(int command);
    void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder icon, int count, out int index);
    void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string icon, int index);
    void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
    void Resolve(IntPtr hwnd, uint flags);
    void SetPath([MarshalAs(UnmanagedType.LPWStr)] string path);
}

public sealed class WeaselShortcut {
    public string TargetPath { get; private set; }
    public string Arguments { get; private set; }
    public string IconLocation { get; private set; }
    public int IconIndex { get; private set; }

    public static WeaselShortcut Read(string file) {
        object instance = new ShellLinkClass();
        try {
            var link = (IShellLinkW)instance;
            ((IPersistFile)instance).Load(file, 0); // STGM_READ; no resolve or save.
            const int capacity = 32768;
            var path = new StringBuilder(capacity);
            var arguments = new StringBuilder(capacity);
            var icon = new StringBuilder(capacity);
            int index;
            link.GetPath(path, capacity, IntPtr.Zero, 0);
            link.GetArguments(arguments, capacity);
            link.GetIconLocation(icon, capacity, out index);
            return new WeaselShortcut {
                TargetPath = path.ToString(),
                Arguments = arguments.ToString(),
                IconLocation = icon.ToString(),
                IconIndex = index
            };
        } finally {
            Marshal.FinalReleaseComObject(instance);
        }
    }
}
