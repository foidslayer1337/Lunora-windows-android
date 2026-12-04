param([Parameter(Mandatory)][string]$App)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class LunoraShot {
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
$null=[LunoraShot]::SetProcessDPIAware()
$null=New-Item screenshots -ItemType Directory -Force
$process=Start-Process $App -PassThru
function Shot($name){
  Start-Sleep -Milliseconds 500
  $r=[LunoraShot+Rect]::new()
  $null=[LunoraShot]::GetWindowRect($process.MainWindowHandle,[ref]$r)
  $bmp=[Drawing.Bitmap]::new($r.Right-$r.Left,$r.Bottom-$r.Top)
  $g=[Drawing.Graphics]::FromImage($bmp);$dc=$g.GetHdc()
  try{$null=[LunoraShot]::PrintWindow($process.MainWindowHandle,$dc,2)}finally{$g.ReleaseHdc($dc)}
  $bmp.Save((Join-Path (Resolve-Path screenshots) ($name+'.png')),[Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose();$bmp.Dispose()
}
try {
  $end=(Get-Date).AddSeconds(30)
  do{Start-Sleep -Milliseconds 200;$process.Refresh()}until($process.MainWindowHandle-ne 0 -or (Get-Date)-gt $end)
  $root=[Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
  Shot 'Szukaj'
  foreach($page in 'LibraryTab','PlayerTab'){
    $b=$root.FindFirst([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,$page))
    $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Shot $page
  }
} finally { if(!$process.HasExited){$null=$process.CloseMainWindow();$null=$process.WaitForExit(6000)} }
