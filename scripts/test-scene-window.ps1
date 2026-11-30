param([Parameter(Mandatory)][int]$TargetProcessId, [switch]$OtherDisplay)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class SceneWindowProbe {
  [StructLayout(LayoutKind.Sequential)] struct Rect {public int Left,Top,Right,Bottom;}
  [StructLayout(LayoutKind.Sequential)] struct Point {public int X,Y;}
  [StructLayout(LayoutKind.Sequential)] struct Info {public int Size;public Rect Monitor,Work;public uint Flags;}
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window,uint flag);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window,out Rect r);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr window,uint flag);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr mon,ref Info info);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr hwnd,int index);
  static IntPtr Find(uint pid,string title) {
    IntPtr h=IntPtr.Zero;uint owner;
    while((h=FindWindowEx(IntPtr.Zero,h,null,title))!=IntPtr.Zero){GetWindowThreadProcessId(h,out owner);if(pid==owner)return h;}
    throw new Exception("QA window missing");
  }
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int cx,int cy,uint flags);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint message,IntPtr wp,IntPtr lp);
  [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
  public static string MoveToOther(uint pid) {
    SetThreadDpiAwarenessContext(new IntPtr(-4));
    var card=Find(pid,"\u684c\u89d2\u65e5\u5386\u63d0\u9192");
    var stage=Find(pid,"\u684c\u89d2\u65e5\u5386\u89d2\u8272\u52a8\u753b");
    var main=Find(pid,"\u684c\u89d2\u65e5\u5386");
    var before=System.Windows.Forms.Screen.FromHandle(card);
    var oldDpi=GetDpiForWindow(card);
    foreach(var screen in System.Windows.Forms.Screen.AllScreens){
      if(screen.DeviceName==before.DeviceName)continue;
      var area=screen.WorkingArea;
      if(!SetWindowPos(card,IntPtr.Zero,area.Left+35,area.Top+30,0,0,0x15))throw new Exception("Cannot move QA bubble");
      PostMessage(main,0x007e,IntPtr.Zero,IntPtr.Zero);
      Rect r;
      for(int i=0;i<80;i++){
        if(GetWindowRect(stage,out r)&&r.Left==area.Left&&r.Right==area.Right&&r.Top==area.Top&&r.Bottom==area.Bottom)
          return String.Format("Second monitor work area verified ({0} -> {1} DPI)",oldDpi,GetDpiForWindow(card));
        System.Threading.Thread.Sleep(100);
      }
      throw new Exception("Stage did not follow display change");
    }
    return "Second monitor not available";
  }
  public static string Test(uint pid) {
    SetThreadDpiAwarenessContext(new IntPtr(-4));
    var stage=Find(pid,"\u684c\u89d2\u65e5\u5386\u89d2\u8272\u52a8\u753b");
    var card=Find(pid,"\u684c\u89d2\u65e5\u5386\u63d0\u9192");
    Rect r,c;var info=new Info{Size=Marshal.SizeOf(typeof(Info))};
    if(!GetWindowRect(stage,out r)||!GetWindowRect(card,out c)||!GetMonitorInfo(MonitorFromWindow(stage,2),ref info))throw new Exception("Geometry unavailable");
    if(!IsWindowVisible(stage)||!r.Equals(info.Work)||GetForegroundWindow()==stage||GetForegroundWindow()==card)throw new Exception("Stage bounds, visibility or focus mismatch");
    var at=GetAncestor(WindowFromPoint(new Point{X=r.Left+3,Y=r.Top+3}),2);
    var target=GetAncestor(WindowFromPoint(new Point{X=(c.Left+c.Right)/2,Y=(c.Top+c.Bottom)/2}),2);
    uint owner;
    GetWindowThreadProcessId(target,out owner);
    string recipient=System.Diagnostics.Process.GetProcessById((int)owner).ProcessName;
    if((GetWindowLong(stage,-20) & 0x80020)!=0x80020) throw new Exception("Transparent layered input flags missing");
    if(recipient=="LockApp" || recipient=="LogonUI") return "Native bounds and pass-through flags verified. Physical hit test deferred: Windows is locked.";
    if(at==stage||target!=card)throw new Exception(String.Format("Hit test at={0}, target={1}, stage={2}, bubble={3}, stageStyle={4:X}, bubbleStyle={5:X}",at,target,stage,card,GetWindowLong(stage,-20),GetWindowLong(card,-20)));
    return "Native hit tests passed, work area "+(r.Right-r.Left)+"x"+(r.Bottom-r.Top);
  }
}
'@
if ($OtherDisplay) { [SceneWindowProbe]::MoveToOther($TargetProcessId) } else { [SceneWindowProbe]::Test($TargetProcessId) }
