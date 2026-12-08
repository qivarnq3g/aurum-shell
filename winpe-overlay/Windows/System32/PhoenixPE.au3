#CS
	///////////////////////////////////////////////////////////////////////////////////////////////////////
	//
	// PhoenixPE Main Loader
	//
	// Script Version.: 1.3.4.0
	// Last Modified..: 2026-09-28
	// AutoIt Version.: 3.3.18.0
	//
	// This script is part of the PhoenixPE project and distributed under the MIT License.
	//
	// Copyright (c) 2014-2026 Jonathan Holmgren (Homes32)
	//
	// Permission is hereby granted, free of charge, to any person obtaining a copy
	// of this software and associated documentation files (the "Software"), to deal
	// in the Software without restriction, including without limitation the rights
	// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
	// copies of the Software, and to permit persons to whom the Software is
	// furnished to do so, subject to the following conditions:
	//
	// The above copyright notice and this permission notice shall be included in all
	// copies or substantial portions of the Software.
	//
	// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
	// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
	// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
	// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
	// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
	// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
	// SOFTWARE.
	//
	///////////////////////////////////////////////////////////////////////////////////////////////////////
#CE

#NoTrayIcon
AutoItSetOption("ExpandEnvStrings", 1)

#include <Constants.au3>
#include <WinAPIsysinfoConstants.au3>    ; $SPI_GETDESKWALLPAPER

#include <HotKey.au3>                    ; Hook CAD, F11, F12
#include <Bass.au3>                      ; Audio
#include "PhoenixPE.Common.au3"          ; PhoenixPE Common functions
#include "PhoenixPE.DiskUtils.au3"       ; Disk utility functions
#include "PhoenixPE.DisplaySettings.au3" ; Change display settings
#include "PhoenixPE.Globals.au3"         ; PhoenixPE global variables
#include "PhoenixPE.SysInfo.au3"         ; PhoenixPE System Info
#include "PhoenixPE.Themes.au3"          ; PhoenixPE Themes/Darkmode
#include "PhoenixPE.Util.au3"            ; PhoenixPE Utility Functions
#include "PhoenixPE.Ventoy.au3"          ; VENTOY Compatibility Check

; ===============================================================================================================================
; Name...........: WinMain
; Description....: Main
; Syntax.........: WinMain()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func WinMain()

	_Singleton("PhoenixPE.Loader", 0)  ;Exit with -1 if we are already running.

	If Not _IsWinPE() Then
		MsgBox(16, "PhoenixPE", "The PhoenixPE loader must be run in a WinPE environment.")
		Exit
	EndIf

	WriteLog("PhoenixPE Startup...")

	; Register Windows messages
	GUIRegisterMsg($WM_DISPLAYCHANGE, "WindowProc")
	GUIRegisterMsg($WM_SETTINGCHANGE, "WindowProc")
	$UWM_TASKBARCREATED = _WinAPI_RegisterWindowMessage("TaskbarCreated") ; Shell32.dll posts 'TaskbarCreated' when taskbar is created and/or DPI is changed
	GUIRegisterMsg($UWM_TASKBARCREATED, "WindowProc")

	; Check for Auto switch to Admin
	$iAutoSwitchToAdmin = RegRead("HKLM\Software\Microsoft\Windows NT\CurrentVersion\Winlogon", "AutoSwitchToAdmin")
	If $iAutoSwitchToAdmin = 1 Then
		SwitchToAdmin()
		While 1 ; Loop Forever - This instance is the WinPE pre-shell so we can't terminate or the world ends.
			Sleep(100)
		WEnd
	EndIf

	; Begin PhoenixPE Startup Sequence
	$hwndOverlay = CreateSplash()
	WriteLog("Hook F11: Returned " & _HotKey_Assign($VK_F11, "ToggleSplash"))
	WriteLog("Hook F12: Returned " & _HotKey_Assign($VK_F12, "ViewDebugLog"))
	InitPE()
	GUIDelete($hwndOverlay)
	$hwndOverlay = CreateSplash()
	PreShellConfig()
	CreateShortcuts()
	$iShellPID = InitShell()
	PostShellConfig()
	Sleep(350)
	GUIDelete($hwndOverlay)
	WriteLog("UnHook F11: Returned " & _HotKey_Assign($VK_F11, ""))
	WriteLog("UnHook F12: Returned " & _HotKey_Assign($VK_F12, ""))
	InitNetwork()

	FastBootDetect()
	ShellExecute("AutoIt3.exe","PhoenixPE.Tray.au3", @ScriptDir) ; Tray Icon

	_WinAPI_EmptyWorkingSet()
	WriteLog("PhoenixPE Startup Complete.")
	; End PhoenixPE Startup Sequence

	Local $iShellWatchdogTimer = TimerInit()

	; Main Loop
	While 1

		; Shell Watchdog
		If TimerDiff($iShellWatchdogTimer) > 1000 Then
			If Not ProcessExists($g_sShellExe) Then
				$iShellPID = InitShell()
			EndIf
			$iShellWatchdogTimer = TimerInit() ; Reset the timer
		EndIf

		Sleep(250)

	WEnd

	_BASS_Free() ; Shutdown Bass on exit. We should never get here, but its good practice.

EndFunc   ;==>WinMain

; ===============================================================================================================================
; Name...........: WindowProc
; Description....: Process any Windows messages registered by GUIRegisterMsg()
; Syntax.........: WindowProc()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func WindowProc($hWnd, $iMsg, $wParam, $lParam)

	Switch $iMsg

		Case $WM_DISPLAYCHANGE

			; Refresh Desktop Icons
			_WinAPI_ShellChangeNotify($SHCNE_ASSOCCHANGED, $SHCNF_IDLIST, 0, 0) ; Force refresh of shell UI (taskbar/icons/etc.)
			_WinAPI_SendMessageTimeout($HWND_BROADCAST, $WM_SETTINGCHANGE, 0, 0)
			_WinAPI_SendMessageTimeout($HWND_BROADCAST, $WM_SETTINGCHANGE, 0, "Display") ; Force DPI/scale and metrics update

			; Refresh/Resize Wallpaper on screen/res change
			Local $sWallpaper = ""
			If Not _WinAPI_SystemParametersInfo($SPI_GETDESKWALLPAPER, $MAX_PATH, $sWallpaper, 0) Then
				$sWallpaper = RegRead("HKCU\Control Panel\Desktop", "Wallpaper")
			EndIf
			_WinAPI_SystemParametersInfo($SPI_SETDESKWALLPAPER, 0, $sWallpaper, $SPIF_UPDATEINIFILE)

		Case $WM_SETTINGCHANGE

			; Update local environment (AutoIt does not listen for Env change broadcasts)
			If $lParam <> 0 Then
				$ilParamStringLen = _WinAPI_StrLen($lParam)
				$lParamString = DllStructCreate("wchar[" & $ilParamStringLen & "]", $lParam)
				$sString = DllStructGetData($lParamString, 1)

				If $sString = "Environment" Then
					Local $sTmpDir = RegRead("HKLM\SYSTEM\ControlSet001\Control\Session Manager\Environment", "TMP")
					Local $sTempDir = RegRead("HKLM\SYSTEM\ControlSet001\Control\Session Manager\Environment", "TEMP")
					EnvSet("TMP", $sTmpDir)
					EnvSet("TEMP", $sTempDir)
					EnvUpdate()
				EndIf
			EndIf

		Case $UWM_TASKBARCREATED

			_WinAPI_OutputDebugString("PhoenixPE: WindowProc(): UWM_TASKBARCREATED")

			$hwndTrayWnd = _WinAPI_FindWindow("Shell_TrayWnd", "")
			If $hwndTrayWnd Then _WinAPI_PostMessage($hwndTrayWnd, 0x5BA, "", "")  ; Show desktop (Win+D)

	EndSwitch

EndFunc   ;==>WindowProc

; ===============================================================================================================================
; Name...........: InitPE
; Description....: Initilizes the WinPE environment, Load display drivers, set initial screen res, set Numlock status, KB Hooks
; Syntax.........: InitPE()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func InitPE()

	SetSplashText("Initializing PhoenixPE...")

	; Version Info
	Local $aWinVer = GetWinver()
	WriteLog($aWinVer[5] & " " & $aWinVer[6] & " (" & $aWinVer[0] & ")")

	; CPU Info
	Local $aCPUInfo = GetCPUInfo()
	WriteLog($aCPUInfo[2] & ", " & Round($aCPUInfo[1] / 1024, 2) & "GHz, " & EnvGet("NUMBER_OF_PROCESSORS") & " logical processor(s)")
	WriteLog(StringReplace(@OSArch, "X", "") & "-bit operating system, " & StringLower(@CPUArch) & "-based processor")

	; RAM Info
	Local $aMemStats = MemGetStats()
	Local $iPhysicalRAM = _GetPhysicallyInstalledSystemMemory()
	WriteLog(Round($iPhysicalRAM / 1024 / 1024, 1) & " GB RAM (" & Round($aMemStats[1] / 1024 / 1024, 1) & " GB usable)")

	; BIOS Mode
	WriteLog("BIOS Mode: " & EnvGet("FIRMWARE_TYPE"))

	; Set NUMLOCK
	Send("{NUMLOCK on}")
	WriteLog("Set Num Lock: ON")

	; Check if we are running in Forensic Mode as this can affect mounting drive Y:
	Local $iSanPolicy = RegRead("HKLM\System\ControlSet001\services\partmgr\Parameters", "SanPolicy")
	Local $iNoAutoMount = RegRead("HKLM\System\ControlSet001\services\mountmgr", "NoAutoMount")
	If $iSanPolicy <> 1 Or $iNoAutoMount = 1 Then WriteLog("PhoenixPE is running in Forensic Mode. Drives may need to be brought online and mounted manually. [SanPolicy: " & $iSanPolicy & ", NoAutoMount: " & $iNoAutoMount & "]")

	; Hook Ctrl+Alt+Del & Ctrl+Shift+End
	Local $iReturn = _HotKey_Assign(BitOR($CK_CONTROL, $CK_ALT, $VK_DELETE), "ExecuteTaskMgr")
	WriteLog("Hook Ctrl+Alt+Del: Returned " & $iReturn)
	Local $iReturn = _HotKey_Assign(BitOR($CK_CONTROL, $CK_SHIFT, $VK_ESCAPE), "ExecuteTaskMgr")
	WriteLog("Hook Ctrl+Shift+Esc: Returned " & $iReturn)

	; Hook Ctrl+Alt+A - Safe Screen Res
	Local $iReturn = _HotKey_Assign(BitOR($CK_CONTROL, $CK_ALT, $VK_A), "SetSafeResolution")

	; Hook Win+Pause/Break - System Information
	Local $iReturn = _HotKey_Assign(BitOR($CK_WIN, $VK_PAUSE), "LaunchSystemInfo")

	SetSplashText("Loading Display Drivers...")
	RunProgramWait(@SystemDir & "\Drvload.exe", "%WinDir%\inf\basicdisplay.inf " _
			& "%WinDir%\inf\basicrender.inf " _
			& "%WinDir%\inf\c_display.inf " _
			& "%WinDir%\inf\display.inf " _
			& "%WinDir%\inf\displayoverride.inf", @ScriptDir, @SW_HIDE)

	SetSplashText("Configuring Display Settings...")
	SetResolution("", 1024, 768, @DesktopDepth, @DesktopRefresh, False, True)
	WriteLog("Current Display Settings: " & @DesktopWidth & "x" & @DesktopHeight & " " & @DesktopDepth & "bit " & @DesktopRefresh & "hz")

EndFunc   ;==>InitPE

; ===============================================================================================================================
; Name...........: InitAudio
; Description....: Initialize Audio Support.
; Syntax.........: InitAudio()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func InitAudio()

	SetSplashText("Initializing Audio Support...")

	; Install HDAudio driver sound cards
	RunProgramWait(@SystemDir & "\pnputil.exe", "/add-driver %WinDir%\inf\hdaudio.inf /install", @ScriptDir, @SW_HIDE)
	Sleep(250)

EndFunc   ;==>InitAudio

; ===============================================================================================================================
; Name...........: PreShellConfig
; Description....: This function contains commands that are run before the Shell is started.
; Syntax.........: PreShellConfig()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: PhoenixAPI AddAutoRun,PreShell writes to this function.
; Related........:
; ===============================================================================================================================
Func PreShellConfig()

	SetSplashText("Preshell Configuration...")
	RunProgram(@SystemDir & "\winpeshl.exe")

	;Ventoy Compatibility - Ventoy's OS hook isn't always reliable so we manually check for the Ventoy signature and mount the ISO if needed.
	SetSplashText("Running Ventoy compatibility check...")
	CheckVentoyCompatibility(true)

	SetSplashText("Mounting CD/USB as drive Y:...")
	RunProgramWait(@SystemDir & "\LetterSwap.exe", "/auto /bootdrive Y: /Log con:", @ScriptDir, @SW_HIDE)

	SetSplashText("Configuring Plug-N-Play...")
	RunProgram(@SystemDir & "\pnputil.exe", "/add-driver %WinDir%\inf\oem*.inf /install", @ScriptDir, @SW_HIDE)

	SetSplashText("Loading additional Configuration...")
	If FileExists(@SystemDir & "\PhoenixPE-UserConfig.a3x") Then RunProgram(@SystemDir & "\AutoIt3.exe", @SystemDir & "\PhoenixPE-UserConfig.a3x")
	If FileExists(@SystemDir & "\PhoenixPE-UserConfig.au3") Then RunProgram(@SystemDir & "\AutoIt3.exe", @SystemDir & "\PhoenixPE-UserConfig.au3")
	If FileExists(@SystemDir & "\PhoenixPE-UserConfig.ini") Then RunProgram(@SystemDir & "\PECMD.exe", "LOAD %Windir%\System32\PhoenixPE-UserConfig.ini")
	If FileExists(@SystemDir & "\PhoenixPE-UserConfig.wcs") Then RunProgram(@SystemDir & "\PECMD.exe", "LOAD %Windir%\System32\PhoenixPE-UserConfig.wcs")
	If FileExists(@SystemDir & "\PhoenixPE-UserConfig.wcz") Then RunProgram(@SystemDir & "\PECMD.exe", "LOAD %Windir%\System32\PhoenixPE-UserConfig.wcz")
	If FileExists("Y:\PhoenixPE-UserConfig.a3x") Then RunProgram(@SystemDir & "\AutoIt3.exe", "Y:\PhoenixPE-UserConfig.a3x")
	If FileExists("Y:\PhoenixPE-UserConfig.au3") Then RunProgram(@SystemDir & "\AutoIt3.exe", "Y:\PhoenixPE-UserConfig.au3")
	If FileExists("Y:\PhoenixPE-UserConfig.ini") Then RunProgram(@SystemDir & "\PECMD.exe", "LOAD Y:\PhoenixPE-UserConfig.ini")
	If FileExists("Y:\PhoenixPE-UserConfig.wcs") Then RunProgram(@SystemDir & "\PECMD.exe", "LOAD Y:\PhoenixPE-UserConfig.wcs")
	If FileExists("Y:\PhoenixPE-UserConfig.wcz") Then RunProgram(@SystemDir & "\PECMD.exe", "LOAD Y:\PhoenixPE-UserConfig.wcz")

	RegWrite("HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ThemeManager", "DllName", "REG_EXPAND_SZ", "%SystemRoot%\resources\Themes\Aero\aerolite.msstyles")
	RegWrite("HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ThemeManager", "ThemeActive", "REG_SZ", "1")
	RegWrite("HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ThemeManager", "ColorName", "REG_SZ", "NormalColor")
	RegWrite("HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ThemeManager", "SizeName", "REG_SZ", "NormalSize")
	RegWrite("HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", "REG_DWORD", 0)
	RegWrite("HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme", "REG_DWORD", 0)
	DllCall("uxtheme.dll", "long", 65, "wstr", @WindowsDir & "\Resources\Themes\Aero\aerolite.msstyles", "wstr", "NormalColor", "wstr", "NormalSize", "dword", 0)

EndFunc   ;==>PreShellConfig

; ===============================================================================================================================
; Name...........: CreateShortcuts
; Description....: Create user defined shortcuts.
; Syntax.........: CreateShortcuts()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: PhoenixAPI AddShortcut writes to this function.
; Related........:
; ===============================================================================================================================
Func CreateShortcuts()

	SetSplashText("Creating Shortcuts...")

    MakeShortcut('X:\Program Files\GoldenShell\golden-shell.exe', @StartMenuCommonDir & "\Programs" & '\System Tools\GoldenShell.lnk', 'X:\Program Files\GoldenShell', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('cmd.exe', @StartMenuCommonDir & "\Programs" & '\Networking\Initialize Network.lnk', '%WinDir%\System32', '/C @Echo InitializeNetwork... & wpeutil.exe InitializeNetwork & pause', 'Initialize Network Settings', '%SystemRoot%\system32\imageres.dll', '', 170, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\PENetwork\PENetwork.exe', @StartMenuCommonDir & "\Programs" & '\Networking\PE Network Manager.lnk', 'X:\Program Files\PENetwork', '', 'Configure Network Settings', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\compmgmt.msc', @StartMenuCommonDir & "\Programs" & '\Administrative Tools\Computer Management.lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\devmgmt.msc', @StartMenuCommonDir & "\Programs" & '\Administrative Tools\Device Manager.lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\diskmgmt.msc', @StartMenuCommonDir & "\Programs" & '\Administrative Tools\Disk Management.lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\services.msc', @StartMenuCommonDir & "\Programs" & '\Administrative Tools\Services.lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\certmgr.msc', @StartMenuCommonDir & "\Programs" & '\Administrative Tools\Certificate Management (User).lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\certlm.msc', @StartMenuCommonDir & "\Programs" & '\Administrative Tools\Certificate Management (Computer).lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('%WinDir%\System32\KeyboardLayout.cmd', @StartMenuCommonDir & "\Programs" & '\Accessibility\Change Keyboard Layout.lnk', '%WinDir%\System32', '', 'Change the system keyboard layout.', '%WinDir%\System32\shell32.dll', '', 173, @SW_SHOWNORMAL)
    MakeShortcut('cmd.exe', @StartMenuCommonDir & "\Programs" & '\Accessories\Command Prompt.lnk', '%WinDir%\System32', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\CrystalDiskInfo\DiskInfo64.exe', @StartMenuCommonDir & "\Programs" & '\System Information\CrystalDiskInfo.lnk', 'X:\Program Files\CrystalDiskInfo', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\NT6Repair\NT6Repair.exe', @StartMenuCommonDir & "\Programs" & '\Diagnostics & Repair\NT6Repair.lnk', 'X:\Program Files\NT6Repair', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\BOOTICE\BOOTICE.exe', @StartMenuCommonDir & "\Programs" & '\Disk Management\BOOTICE.lnk', 'X:\Program Files\BOOTICE', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\DiskGenius\DiskGenius.exe', @StartMenuCommonDir & "\Programs" & '\Disk Management\DiskGenius.lnk', 'X:\Program Files\DiskGenius', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\7-Zip\7zFM.exe', @StartMenuCommonDir & "\Programs" & '\File Management\7-Zip File Manager.lnk', 'X:\Program Files\7-Zip', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\Explorer++\Explorer++.exe', @StartMenuCommonDir & "\Programs" & '\File Management\Explorer++.lnk', 'X:\Program Files\Explorer++', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\Gonavo\Gonavo.exe', @StartMenuCommonDir & "\Programs" & '\File Management\Gonavo.lnk', 'X:\Program Files\Gonavo', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\WLU\WLU_x64.exe', @StartMenuCommonDir & "\Programs" & '\Password Recovery\Windows Login Unlocker.lnk', 'X:\Program Files\WLU', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\Notepad3\Notepad3.exe', @StartMenuCommonDir & "\Programs" & '\Productivity\Notepad3.lnk', 'X:\Program Files\Notepad3', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\SumatraPDF\SumatraPDF.exe', @StartMenuCommonDir & "\Programs" & '\Productivity\SumatraPDF.lnk', 'X:\Program Files\SumatraPDF', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\Rufus\rufus.exe', @StartMenuCommonDir & "\Programs" & '\Disk Management\Rufus.lnk', 'X:\Program Files\Rufus', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\WinDirStat\WinDirStat.exe', @StartMenuCommonDir & "\Programs" & '\Disk Management\WinDirStat.lnk', 'X:\Program Files\WinDirStat', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\DISM++\Dism++x64.exe', @StartMenuCommonDir & "\Programs" & '\System Tools\DISM++.lnk', 'X:\Program Files\DISM++', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\SystemInformer\SystemInformer.exe', @StartMenuCommonDir & "\Programs" & '\System Tools\System Informer.lnk', 'X:\Program Files\SystemInformer', '', '', '', '', 0, @SW_SHOWNORMAL)
    MakeShortcut('X:\Program Files\WinNTSetup\WinNTSetup_x64.exe', @StartMenuCommonDir & "\Programs" & '\WinNTSetup.lnk', 'X:\Program Files\WinNTSetup', '', '', '', '', 0, @SW_SHOWNORMAL)
EndFunc   ;==>CreateShortcuts

; ===============================================================================================================================
; Name...........: InitShell
; Description....: Start the Shell. The executable name is stored in the Global Var: $g_sShellExe
;                  Ex. $g_sShellExe = "Explorer.exe"
; Syntax.........: InitShell()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........: $g_sShellExe
; ===============================================================================================================================
Func InitShell()

	WriteLog("Loading the Shell...")

	If ProcessExists($g_sShellExe) Then
		WriteLog("The Shell is already running.")
		Return -1
	Else
		Switch ($g_sShell)
			Case "Explorer"
				$g_sShellExe = "Explorer.exe"
				$iShellPID = RunProgram($g_sShellExe)
				Return $iShellPID
			Case "WinXShell"
				$g_sShellExe = "WinXShell.exe"
				$iShellPID = RunProgram('"X:\Program Files\WinXShell\WinXShell.exe"', "-winpe", "X:\Program Files\WinXShell")
				Return $iShellPID
		EndSwitch
	EndIf

EndFunc   ;==>InitShell

; ===============================================================================================================================
; Name...........: PostShellConfig
; Description....: This function contains commands that are run after the Shell is started.
; Syntax.........: PostShellConfig()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: PhoenixAPI AddAutoRun,PostShell writes to this function.
; Related........:
; ===============================================================================================================================
Func PostShellConfig()

	SetSplashText("PostShell Processing...")
	FileSetAttrib("%SystemDrive%\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup", "+SH")
	FileSetAttrib("%SystemDrive%\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup", "+SH")
	FileSetAttrib("%SystemDrive%\Users\Default\Desktop\desktop.ini", "-RSH")
	FileDelete("%SystemDrive%\Users\Default\Desktop\desktop.ini")
	FileSetAttrib("%SystemDrive%\Users\Public\Desktop\desktop.ini", "-RSH")
	FileDelete("%SystemDrive%\Users\Public\Desktop\desktop.ini")

	; Battery.inf
	RunProgram(@SystemDir & "\pnputil.exe", "/add-driver %WinDir%\inf\battery.inf /install", @ScriptDir, @SW_HIDE)

	; Work around windows restrictions preventing pin from removable media
	; The %RamDrive% environment variable is set in the ImDisk/AIM RamDisk script
	If FileExists("%RamDrive%") Then
		If FileExists("Y:\%ProgramsDir%\") Then
			$ret = FileCreateNTFSLink("Y:\%ProgramsDir%", "%RamDrive%\%ProgramsDir%")
			WriteLog("FileCreateNTFSLink(): [%RamDrive%\%ProgramsDir%] --> [Y:\%ProgramsDir%] Returned [" & $ret & _WinAPI_GetLastError() & "] - " & _WinAPI_GetLastErrorMessage())
		EndIf
	EndIf

	If $g_sShell = "Explorer" Then
		RunProgramWait(@SystemDir & "\PinUtil.exe", "--Config %Windir%\System32\PinUtil.ini", @ScriptDir, @SW_HIDE)
	EndIf

    SetSplashText("Starting GoldenShell...")
    RunProgram('"X:\Program Files\GoldenShell\golden-shell.exe"', '', 'X:\Program Files\GoldenShell', @SW_SHOWNORMAL)

    SetSplashText("Starting Gonavo...")
    RunProgram('"X:\Program Files\Gonavo\Gonavo.exe"', '--background', 'X:\Program Files\Gonavo', @SW_SHOWNORMAL)

EndFunc   ;==>PostShellConfig

; ===============================================================================================================================
; Name...........: InitNetwork
; Description....: Initialize Network Support
; Syntax.........: InitNetwork()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func InitNetwork()

	RunProgram(@SystemDir & "\Drvload.exe", "%WinDir%\inf\athw8.inf " _
			& "%WinDir%\inf\netathr.inf " _
			& "%WinDir%\inf\netathr10.inf " _
			& "%WinDir%\inf\netbc63.inf " _
			& "%WinDir%\inf\netbc64.inf " _
			& "%WinDir%\inf\netrtwlane.inf " _
			& "%WinDir%\inf\netrtwlane_13.inf " _
			& "%WinDir%\inf\netrtwlanu.inf " _
			& "%WinDir%\inf\netwbn02.inf " _
			& "%WinDir%\inf\netwen00.inf " _
			& "%WinDir%\inf\netwen01.inf " _
			& "%WinDir%\inf\netwlan92de.inf " _
			& "%WinDir%\inf\netwlv32.inf " _
			& "%WinDir%\inf\netwns32.inf " _
			& "%WinDir%\inf\netwsn00.inf " _
			& "%WinDir%\inf\netwtn02.inf " _
			& "%WinDir%\inf\netwtn04.inf", @ScriptDir, @SW_HIDE)

	RunProgramWait(@SystemDir & "\SetWG.exe", "WORKGROUP", @ScriptDir, @SW_HIDE)
	RunProgramWait(@SystemDir & "\Net.exe", "Start Wlansvc", @ScriptDir, @SW_HIDE)
	RunProgramWait(@SystemDir & "\Net.exe", "Start WinHttpAutoProxySvc", @ScriptDir, @SW_HIDE)
	RegWrite("HKLM\SYSTEM\Setup", "SystemSetupInProgress", "REG_DWORD", 0)
	RunProgramWait(@SystemDir & "\Net.exe", "Start netprofm", @ScriptDir, @SW_HIDE)
	RegWrite("HKLM\SYSTEM\Setup", "SystemSetupInProgress", "REG_DWORD", 1)
	RunProgram('"X:\Program Files\PENetwork\PENetwork.exe"', '', 'X:\Program Files\PENetwork', @SW_MINIMIZE)

EndFunc   ;==>InitNetwork

; ===============================================================================================================================
; Name...........: SwitchToAdmin
; Description....: Prepare for and switch the user from SYSTEM to Administrator
; Syntax.........: SwitchToAdmin()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func SwitchToAdmin()

	SetSplashText("Preparing to login as Admin...")

	; Reset the flag so it doesn't run again on admin login
	RegWrite("HKLM\Software\Microsoft\Windows NT\CurrentVersion\Winlogon", "AutoSwitchToAdmin", "REG_DWORD", 0)

	; We always want to grab the latest copy of the default user hive in case it was modified post-build.
	FileCopy("%Windir%\System32\config\Default", "X:\Users\Default\NTUSER.DAT", $FC_OVERWRITE + $FC_CREATEPATH)

	; Join Workgroup (required for switch user)
	RunProgramWait(@SystemDir & "\SetWG.exe", "WORKGROUP", @ScriptDir, @SW_HIDE)

	; Start the Secondary Logon Service
	RunProgramWait(@SystemDir & "\sc.exe", "Start seclogon", @ScriptDir, @SW_HIDE)

	; Switch User
	RunProgram(@SystemDir & "\tsdiscon.exe")

EndFunc   ;==>SwitchToAdmin

; Entry Point
WinMain()
