param(
    [Parameter(Mandatory)][int]$TargetProcessId,
    [Parameter(Mandatory)][ValidateSet("Clock", "Resume", "Hide", "TrayClick", "TraySettings", "TrayPinned", "WaitHidden", "WaitShown")][string]$Action
)
$ErrorActionPreference = "Stop"
# Locate the test process's window even when it is hidden in the tray.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class TestWindow {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", SetLastError=true)]
    static extern bool PostMessage(IntPtr window, uint message, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")]
    static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window,uint message,IntPtr wp,IntPtr lp);
    [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] static extern uint GetMenuItemID(IntPtr menu,int index);
    [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr menu,uint index,uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetMenuString(IntPtr menu,uint index,StringBuilder text,int size,uint flags);
    static IntPtr Owned(int pid,string cls) {
        IntPtr h=IntPtr.Zero; uint owner;
        while((h=FindWindowEx(IntPtr.Zero,h,cls,null))!=IntPtr.Zero) {
            GetWindowThreadProcessId(h,out owner);
            if(owner==pid) return h;
        }
        return IntPtr.Zero;
    }
    public static bool Menu(int pid,bool openSettings) {
        IntPtr tray = Owned(pid,"tray_icon_app");
        if(tray==IntPtr.Zero) throw new Exception("QA tray unavailable");
        Send(pid,6002,0x0205);
        uint command=0;
        try {
            for(int attempt=0;attempt<80;attempt++) {
                System.Threading.Thread.Sleep(40);
                IntPtr popup=Owned(pid,"#32768");
                if(popup==IntPtr.Zero) continue;
                IntPtr menu=SendMessage(popup,0x01E1,IntPtr.Zero,IntPtr.Zero);
                string label=openSettings?"\u8bbe\u7f6e\u2026":"\u7a97\u53e3\u7f6e\u9876";
                for(int i=0;i<GetMenuItemCount(menu);i++) {
                    var text=new StringBuilder(100);
                    GetMenuString(menu,(uint)i,text,100,0x400);
                    if(text.ToString()!=label) continue;
                    if(openSettings) command=GetMenuItemID(menu,i);
                    return (GetMenuState(menu,(uint)i,0x400)&8)!=0;
                }
            }
            throw new Exception("QA tray menu item unavailable");
        } finally {
            PostMessage(tray,0x001F,IntPtr.Zero,IntPtr.Zero);
            if(command!=0) PostMessage(tray,0x0111,(IntPtr)command,IntPtr.Zero);
        }
    }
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
    TraySettings { [void][TestWindow]::Menu($TargetProcessId,$true) }
    TrayPinned { [TestWindow]::Menu($TargetProcessId,$false) }
    TrayClick { [TestWindow]::Send($TargetProcessId, 6002, 0x0202) }
    Clock  { [TestWindow]::Send($TargetProcessId, 0x001e, 0) }
    Resume { [TestWindow]::Send($TargetProcessId, 0x0218, 18) }
    Hide   { [TestWindow]::Send($TargetProcessId, 0x0010, 0) }
}
