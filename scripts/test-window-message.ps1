param(
    [Parameter(Mandatory)][int]$TargetProcessId,
    [Parameter(Mandatory)][ValidateSet("Clock", "Resume", "Hide", "TrayClick", "WaitHidden", "WaitShown")][string]$Action
)
$ErrorActionPreference = "Stop"
# Locate the test process's window even when it is hidden in the tray.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TestWindow {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", SetLastError=true)]
    static extern bool PostMessage(IntPtr window, uint message, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")]
    static extern bool IsWindowVisible(IntPtr window);
    static void WaitVisible(IntPtr window, bool expected) {
        for (int i = 0; i < 100 && IsWindowVisible(window) != expected; i++) System.Threading.Thread.Sleep(25);
        if (IsWindowVisible(window) != expected) throw new InvalidOperationException("Unexpected window visibility");
    }
    public static void Send(int processId, uint message, int parameter) {
        IntPtr window = IntPtr.Zero;
        // tray-icon registers its Shell_NotifyIcon callback on this hidden window.
        bool tray = message == 6002;
        while ((window = FindWindowEx(IntPtr.Zero, window, tray ? "tray_icon_app" : null,
            tray ? null : "\u684c\u89d2\u65e5\u5386")) != IntPtr.Zero) {
            uint pid;
            GetWindowThreadProcessId(window, out pid);
            if (pid != processId) continue;
            if (message == 0) {
                WaitVisible(window, parameter != 0);
                return;
            }
            if (!PostMessage(window, message, tray ? IntPtr.Zero : (IntPtr)parameter, tray ? (IntPtr)parameter : IntPtr.Zero))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            if (message == 0x0010) WaitVisible(window, false);
            return;
        }
        throw new InvalidOperationException("No calendar window for process " + processId);
    }
}
'@
switch ($Action) {
    WaitShown { [TestWindow]::Send($TargetProcessId, 0, 1) }
    WaitHidden { [TestWindow]::Send($TargetProcessId, 0, 0) }
    TrayClick { [TestWindow]::Send($TargetProcessId, 6002, 0x0202) }
    Clock  { [TestWindow]::Send($TargetProcessId, 0x001e, 0) }
    Resume { [TestWindow]::Send($TargetProcessId, 0x0218, 18) }
    Hide   { [TestWindow]::Send($TargetProcessId, 0x0010, 0) }
}
