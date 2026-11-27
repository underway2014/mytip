param([Parameter(Mandatory)][int]$TargetProcessId)
$ErrorActionPreference = "Stop"
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class PopupGeometry {
  [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] struct Info { public int Size; public Rect Monitor, Work; public uint Flags; }
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd,out Rect r);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd,uint flags);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr monitor, ref Info info);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
  public static string Read(uint pid) {
    SetThreadDpiAwarenessContext(new IntPtr(-4));
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero,h,null,"\u684c\u89d2\u65e5\u5386\u63d0\u9192")) != IntPtr.Zero) {
      uint owner; GetWindowThreadProcessId(h,out owner);
      if (owner != pid) continue;
      Rect r; var info = new Info {Size=Marshal.SizeOf(typeof(Info))};
      if (!GetWindowRect(h,out r) || !GetMonitorInfo(MonitorFromWindow(h,2),ref info)) throw new Exception("Window geometry unavailable");
      return String.Format("{0},{1},{2},{3}", r.Left+r.Right-info.Work.Left-info.Work.Right,r.Top+r.Bottom-info.Work.Top-info.Work.Bottom, IsWindowVisible(h)?1:0,GetForegroundWindow()==h?1:0);
    }
    throw new Exception("Reminder window not found");
  }
}
'@
[PopupGeometry]::Read($TargetProcessId)
