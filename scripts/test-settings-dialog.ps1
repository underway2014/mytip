param([Parameter(Mandatory)][int]$TargetProcessId,
      [Parameter(Mandatory)][string]$DialogTitle, [string]$FileName, [switch]$Folder)
$ErrorActionPreference = "Stop"
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Collections.Generic;
public static class SettingsDialog {
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window,uint message,IntPtr wp,IntPtr lp);
  delegate bool Child(IntPtr h,IntPtr unused);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h,Child cb,IntPtr unused);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder text,int n);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h,uint msg,IntPtr param,string text);
  static string Class(IntPtr h) { var b=new StringBuilder(128); GetClassName(h,b,b.Capacity); return b.ToString(); }
  public static bool Fill(IntPtr dialog,string name) {
    IntPtr field=IntPtr.Zero;
    EnumChildWindows(dialog,delegate(IntPtr h,IntPtr u) {
      if(Class(h)=="Edit" && IsWindowVisible(h) && (GetDlgCtrlID(h)==1152 || Class(GetParent(h))=="ComboBox")) {
        field=h;return false;
      }
      return true;
    },IntPtr.Zero);
    return field!=IntPtr.Zero && SendMessage(field,0x000C,IntPtr.Zero,name)!=IntPtr.Zero;
  }
  public static string Describe(IntPtr dialog) {
    var fields=new List<string>();
    EnumChildWindows(dialog,delegate(IntPtr h,IntPtr u) {fields.Add(Class(h)+"#"+GetDlgCtrlID(h)); return true;},IntPtr.Zero);
    return String.Join(",",fields);
  }
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr window,int id);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder text,int n);
  public static string VisibleDialogs(uint pid) {
    var titles=new List<string>(); IntPtr h=IntPtr.Zero;
    while((h=FindWindowEx(IntPtr.Zero,h,"#32770",null))!=IntPtr.Zero) {
      uint owner; GetWindowThreadProcessId(h,out owner);
      if(owner==pid && IsWindowVisible(h)) { var b=new StringBuilder(120);GetWindowText(h,b,b.Capacity);titles.Add(b.ToString()); }
    }
    return String.Join(",",titles);
  }
  public static IntPtr Find(uint pid,string title) {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero,h,"#32770",title)) != IntPtr.Zero) {
      uint owner; GetWindowThreadProcessId(h,out owner);
      if(owner==pid && IsWindowVisible(h)) return h;
    }
    return IntPtr.Zero;
  }
}
'@
$limit = [DateTime]::UtcNow.AddSeconds(12)
do {
    $hwnd = [SettingsDialog]::Find($TargetProcessId,$DialogTitle)
    if ($hwnd -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 100
} while ([DateTime]::UtcNow -lt $limit)
if ($hwnd -eq [IntPtr]::Zero) { throw ("QA dialog unavailable: $DialogTitle. Visible: " + [SettingsDialog]::VisibleDialogs($TargetProcessId)) }
if ($FileName) {
    while (![SettingsDialog]::Fill($hwnd,$FileName)) {
        if ([DateTime]::UtcNow -ge $limit) { throw ("File name field unavailable: " + [SettingsDialog]::Describe($hwnd)) }
        Start-Sleep -Milliseconds 100
    }
}
$buttonId = 1
$button = [SettingsDialog]::GetDlgItem($hwnd,$buttonId)
# Windows can assign IDCANCEL to the sole dismiss button of an information box.
if (!$FileName -and $button -eq [IntPtr]::Zero) {
    $buttonId = 2
    $button = [SettingsDialog]::GetDlgItem($hwnd,$buttonId)
}
[void][SettingsDialog]::PostMessage($hwnd,0x111,[IntPtr]$buttonId,$button)
if ($Folder) {
    # A folder picker first navigates into the typed directory, then confirms it.
    Start-Sleep -Milliseconds 500
    if ([SettingsDialog]::Find($TargetProcessId,$DialogTitle) -eq $hwnd) {
        [void][SettingsDialog]::PostMessage($hwnd,0x111,[IntPtr]$buttonId,$button)
    }
}
$limit = [DateTime]::UtcNow.AddSeconds(5)
while ([SettingsDialog]::Find($TargetProcessId,$DialogTitle) -eq $hwnd) {
    if ([DateTime]::UtcNow -ge $limit) { throw ("QA dialog still open: $DialogTitle " + [SettingsDialog]::Describe($hwnd)) }
    Start-Sleep -Milliseconds 80
}
