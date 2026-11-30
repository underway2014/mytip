param([Parameter(Mandatory)][int]$TargetProcessId, [double]$X = 0.5, [double]$Y = (13/14))
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
public class CardBackdrop : Form {
  protected override bool ShowWithoutActivation { get { return true; } }
  [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left,Top,Right,Bottom; }
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr dpi);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr window,int index);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window,out Rect rect);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window,IntPtr after,int x,int y,int w,int h,uint flags);
  public static string Sample(uint pid, double x, double y) {
    SetThreadDpiAwarenessContext(new IntPtr(-4));
    IntPtr card = IntPtr.Zero;
    do {
      card = FindWindowEx(IntPtr.Zero,card,null,"\u684c\u89d2\u65e5\u5386");
      if(card == IntPtr.Zero) throw new Exception("QA card not found");
      uint owner; GetWindowThreadProcessId(card,out owner);
      if(owner == pid) break;
    } while(true);
    if(!IsWindowVisible(card)) throw new Exception("Card is hidden");
    Rect r; if(!GetWindowRect(card,out r)) throw new Exception("Cannot read card bounds");
    using (var form = new CardBackdrop()) using (var pixel = new Bitmap(1,1)) using (var g = Graphics.FromImage(pixel)) {
      form.FormBorderStyle = FormBorderStyle.None;
      form.ShowInTaskbar = false;
      form.StartPosition = FormStartPosition.Manual;
      form.Bounds = Rectangle.FromLTRB(r.Left-80,r.Top,r.Right,r.Bottom);
      form.Show();
      form.Bounds = Rectangle.FromLTRB(r.Left-80,r.Top,r.Right,r.Bottom);
      bool pinned = (GetWindowLong(card,-20) & 8) != 0;
      try {
      // Keep the pair above unrelated windows without taking keyboard focus.
      SetWindowPos(form.Handle,new IntPtr(-1),0,0,0,0,0x13);
      if(!SetWindowPos(card,new IntPtr(-1),0,0,0,0,0x13)) throw new Exception("Cannot position QA card");
      int[] values = new int[2];
      for(int i=0; i<2; i++) {
        form.BackColor = i==0 ? Color.Black : Color.White;
        form.Refresh(); Application.DoEvents(); Thread.Sleep(180);
        // Wait for the compositor to present the new wall before sampling the card.
        for(int attempt=0; ; attempt++) {
          g.CopyFromScreen(r.Left-48,r.Top+28,0,0,new Size(1,1));
          if(Math.Abs(pixel.GetPixel(0,0).R - i*255) <= 5) break;
          if(attempt == 20) throw new Exception("Test backdrop obscured: wall " + i + ", pixel " + pixel.GetPixel(0,0) + ", form " + form.Bounds);
          Application.DoEvents(); Thread.Sleep(80);
        }
        g.CopyFromScreen(r.Left+(int)((r.Right-r.Left)*x),r.Top+(int)((r.Bottom-r.Top)*y),0,0,new Size(1,1));
        values[i]=pixel.GetPixel(0,0).ToArgb() & 0xffffff;
      }
      return String.Join(",",values);
      } finally { if(!pinned) SetWindowPos(card,new IntPtr(-2),0,0,0,0,0x13); }
    }
  }
}
'@
[CardBackdrop]::Sample($TargetProcessId, $X, $Y)
