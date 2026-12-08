#CS
///////////////////////////////////////////////////////////////////////////////////////////////////////
//
// PhoenixPE Common Functions
//
// Script Version.: 1.0.5.0
// Last Modified..: 2026-02-04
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

#include-once

#include <Bass.au3>              ; Audio
#include <Constants.au3>
#include <File.au3>              ; PathSplit
#include <GUIConstantsEx.au3>
#include <WinAPIError.au3>       ; GetLastError, GetLastErrorMessage
#include <WinAPIGdi.au3>         ; RedrawWindow
#include <WinAPIProc.au3>        ; OpenProcess, GetExitCodeProcess
#include <WindowsConstants.au3>

#include "PhoenixPE.Globals.au3" ; PhoenixPE global variables
#include "PhoenixPE.DisplaySettings.au3" ; Change display settings

; ===============================================================================================================================
; Name...........: MakeShortcut
; Description....: Create shortcuts.
; Syntax.........: MakeShortcut($sFile, $sLnk, $sWorkDir = @ScriptDir, $sArgs = "", $sDesc = "", $sIcon = "", $sHotkey = "", $iIconNumber = 0, $iState = @SW_SHOWNORMAL)
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Used by PhoenixAPI AddShortcut command to create shortcuts.
; Related........:
; ===============================================================================================================================
Func MakeShortcut($sFile, $sLnk, $sWorkDir = @ScriptDir, $sArgs = "", $sDesc = "", $sIcon = "", $sHotkey = "", $iIconNumber = 0, $iState = @SW_SHOWNORMAL)

	Local $sDrive = "", $sDir = "", $sFileName = "", $sExtension = ""
	Local $aPathSplit = _PathSplit($sLnk, $sDrive, $sDir, $sFileName, $sExtension)

	If Not FileExists($sDrive & $sDir) Then DirCreate($sDrive & $sDir)
	Local $iRet = FileCreateShortcut($sFile, $sLnk, $sWorkDir, $sArgs, $sDesc, $sIcon, $sHotkey, $iIconNumber, $iState)
	If $iRet = 1 Then
		$sReturn = "[1] - Success"
	Else
		$sReturn = "[" & $iRet & "] - Failed"
	EndIf
	WriteLog("MakeShortcut(): [" & $sLnk & "] --> [" & $sFile & "] Returned: " & $sReturn)

EndFunc   ;==>MakeShortcut

; ===============================================================================================================================
; Name...........: RunProgram
; Description....: Run a program and continue executing.
; Syntax.........: RunProgram($sProgramExe, $sArgs = "", $sWorkDir = @ScriptDir, $iShowFlag = "")
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Used by PhoenixAPI AddAutoRun,x,NoWait and AddAutoRun,x,HideNoWait
; Related........:
; ===============================================================================================================================
Func RunProgram($sProgramExe, $sArgs = "", $sWorkDir = @ScriptDir, $iShowFlag = @SW_SHOWNORMAL)

	Local $sCmd = $sProgramExe & ($sArgs = "" ? "" : " ") & $sArgs
	Local $iPID = Run($sCmd, $sWorkDir, $iShowFlag)
	If $iPID = 0 Then
		WriteLog("RunProgram(): [" & $sCmd & "] failed. Error: [" & _WinAPI_GetLastError() & "] - " & _WinAPI_GetLastErrorMessage())
		Return False
	Else
		WriteLog("RunProgram(): [" & $sCmd & "] PID " & $iPID & " started.")
		Return $iPID
	EndIf

EndFunc   ;==>RunProgram

; ===============================================================================================================================
; Name...........: RunProgramWait
; Description....: Run a program and wait for it to terminate before continuing.
; Syntax.........: RunProgramWait($sProgramExe, $sArgs = "", $sWorkDir = @ScriptDir, $iShowFlag = "")
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Used by PhoenixAPI AddAutoRun,x,Wait and AddAutoRun,x,HideWait
; Related........:
; ===============================================================================================================================
Func RunProgramWait($sProgramExe, $sArgs = "", $sWorkDir = @ScriptDir, $iShowFlag = @SW_SHOWNORMAL)

	Local $sCmd = $sProgramExe & ($sArgs = "" ? "" : " ") & $sArgs
	WriteLog("RunProgramWait(): [" & $sCmd & "] >>")
	Local $iPID = Run($sCmd, $sWorkDir, $iShowFlag, $STDERR_MERGED)
	If $iPID = 0 Then
		WriteLog("RunProgramWait(): [" & $sProgramExe & "] failed. Error: [" & _WinAPI_GetLastError() & "] - " & _WinAPI_GetLastErrorMessage())
	Else
		Local $hProcess = _WinAPI_OpenProcess($PROCESS_QUERY_LIMITED_INFORMATION, 0, $iPID, True)
		Local $sOutput = ""

		Do
			$sOutput = StdoutRead($iPID)
			If Not $sOutput = "" Then WriteLog("  " & $sOutput)
		Until @error ; Exit the loop if the process closes or StdoutRead/StderrRead returns an error.

		WriteLog("<< [" & $sProgramExe & "] Returned " & _WinAPI_GetExitCodeProcess($hProcess))
		_WinAPI_CloseHandle($hProcess)
	EndIf

EndFunc   ;==>RunProgramWait

; ===============================================================================================================================
; Name...........: CreateSplash
; Description....: Create a full screen overlay.
; Syntax.........: CreateSplash()
; Parameters.....:
; Return values..: hWnd - Handle to the splash screen window.
; Author.........: Homes32
; Remarks........: Destroy with GUIDelete($hWnd) when you are finished.
; Related........:
; ===============================================================================================================================
Func CreateSplash()

	Local Const $CLEARTYPE_QUALITY = 5
	Local $sWinTitle = "PhoenixPE_SplashWnd"

	Local $hWnd = GUICreate($sWinTitle, @DesktopWidth, @DesktopHeight, -1, -1, BitOR($WS_POPUP, $WS_OVERLAPPED, $WS_CLIPSIBLINGS, $DS_MODALFRAME, $DS_SETFOREGROUND), BitOR($WS_EX_TOOLWINDOW, $WS_EX_TOPMOST))

	; Set the background color to WinLogon background color. This is used in the event the user has not configured a wallpaper.
	Local $sBkColorRGB = RegRead("HKLM\Software\Microsoft\Windows NT\CurrentVersion\Winlogon","Background")
	If @error Then
		Local $sBkColor = 0x000000 ; Background color is not configured. Fallback to black.
	Else
		Local $aRGB = StringSplit($sBkColorRGB, " ", 2) ; Split into 0-indexed array
		Local $iColor = BitOR(BitShift(Int($aRGB[0]), -16), BitShift(Int($aRGB[1]), -8), Int($aRGB[2])) ; Convert RGB to Hex
		Local $sBkColor = "0x" & Hex($iColor, 6)
	EndIf
	GUISetBkColor($sBkColor, $hWnd)

	Local $pic = GUICtrlCreatePic("", 0, 0, @DesktopWidth, @DesktopHeight)
	GUICtrlSetState($pic, $GUI_DISABLE)

	If $g_sSplashImg <> "" And FileExists($g_sSplashImg) Then
		GUICtrlSetImage($pic, $g_sSplashImg)
	Else
		GUICtrlSetState($pic, $GUI_HIDE) ; No wallpaper. Fallback to background color.
	EndIf

	Local $idStatusLabel = GUICtrlCreateLabel("", 60, 40, @DesktopWidth / 2, @DesktopHeight / 2)
	GUICtrlSetFont($idStatusLabel, 12, 700, 0, "SegoUI", $CLEARTYPE_QUALITY)

	Local $sTxtColorRGB = RegRead("HKLM\Software\Microsoft\Windows NT\CurrentVersion\Winlogon","SplashTextColor") ; Undocumented, allow power users to change splash text color.
	If @error Then
		Local $sTxtColor = 0xFFFFFF ; Text color is not configured. Fallback to white.
	Else
		Local $aTxtRGB = StringSplit($sTxtColorRGB, " ", 2) ; Split into 0-indexed array
		Local $iTxtColor = BitOR(BitShift(Int($aTxtRGB[0]), -16), BitShift(Int($aTxtRGB[1]), -8), Int($aTxtRGB[2])) ; Convert RGB to Hex
		Local $sTxtColor = "0x" & Hex($iTxtColor, 6)
	EndIf
	GUICtrlSetColor($idStatusLabel, $sTxtColor)
	GUICtrlSetBkColor($idStatusLabel, $GUI_BKCOLOR_TRANSPARENT)

	GUISetState(@SW_SHOW, $hWnd)

	Return $hWnd

EndFunc   ;==>CreateSplash

; ===============================================================================================================================
; Name...........: ToggleSplash
; Description....: Toggle the splash screen visiblility
; Syntax.........: ToggleSplash()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func ToggleSplash()

	Local $sWinTitle = "PhoenixPE_SplashWnd"

	$aWindows = WinList($sWinTitle)
	If $aWindows[0][0] <> 0 Then
		$WindowState = (BitAND(WinGetState($sWinTitle), $WIN_STATE_VISIBLE)) = $WIN_STATE_VISIBLE ? @SW_HIDE : @SW_SHOW
		GUISetState($WindowState, $aWindows[1][1])
	Else
		WriteLog("ToggleSplash(): Error: Cound not find Splash window.")
	EndIf

EndFunc   ;==>ToggleSplash

; ===============================================================================================================================
; Name...........: SetSplashText
; Description....: Set the text displayed on the Splash screen
; Syntax.........: SetSplashText($sText)
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func SetSplashText($sText)

	Local $sWinTitle = "PhoenixPE_SplashWnd"

	$aWindows = WinList($sWinTitle)
	If $aWindows[0][0] <> 0 Then
		ControlSetText($sWinTitle, "", "Static2", $sText)
		_WinAPI_RedrawWindow($aWindows[1][1])
	Else
		WriteLog("SetSplashText(): Error: Cound not find Splash window.")
	EndIf

	If $sText <> "" Then WriteLog($sText)

EndFunc   ;==>SetSplashText

; ===============================================================================================================================
; Name...........: WriteLog
; Description....: Write to the log file defined by Global Var $g_sLogFile.
; Syntax.........: WriteLog($sMsg)
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........: $g_sLogFile
; ===============================================================================================================================
Func WriteLog($sMsg)

	FileWriteLine($g_sLogFile, @HOUR & ":" & @MIN & ":" & @SEC & ":" & @MSEC & " " & $sMsg)

EndFunc   ;==>WriteLog

; #FUNCTION# ====================================================================================================================
; Name...........: PlayAudioFile
; Description....: Play an audio file.
; Syntax.........: PlayAudioFile($sAudioFile)
; Parameters.....: sAudioFile = Full path to the audio file (mp3/ogg/acc/wav/etc.)
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related .......:
; ===============================================================================================================================
Func PlayAudioFile($sAudioFile)

	_BASS_STARTUP("BASS.dll")
	_BASS_Init(0, -1, 44100, 0, "")

	;Check if bass initiated correctly.  If not, we cannot continue.
	If @error Then
		WriteLog("PlayAudioFile(): Error: Could not initialize audio. [" & @error & "]")
		Return -1
	EndIf

	;Create a stream from that file.
	$hAudioStream = _BASS_StreamCreateFile(False, $sAudioFile, 0, 0, 0)

	;Check if we opened the file correctly.
	If @error Then
		WriteLog("PlayAudioFile(): Error: Could not load audio file. [" & @error & "]")
		Return 1
	EndIf

	;Iniate playback
	_BASS_ChannelPlay($hAudioStream, 1)

EndFunc   ;==>PlayAudioFile

; #FUNCTION# ====================================================================================================================
; Name...........: SetFTA
; Description....: Set File type association in Win11.
; Syntax.........: SetFTA($sFileExt, $sProgId)
; Parameters.....: $sFileExt = File extension to associate.
;                  $sProgID = Program ID to associate with. (eg. 'pdffile'. Must exist in HKCR)
; Return values..:
; Author.........: Homes32
; Remarks........: Depends on SetUserFTA.exe
; Related .......:
; ===============================================================================================================================
Func SetFTA($sFileExt, $sProgId)

    ; Avoid the annoying nag popup first run and every 10x times
    RegWrite("HKEY_CURRENT_USER\Software\Kolbicz IT\SetUserFTA", "RunCount", "REG_DWORD", 2)
	; Wait to avoid incrementing the RunCount with multiple calls
	RunProgramWait(@SystemDir & "\SetUserFTA.exe", $sFileExt & ' ' & $sProgId, @ScriptDir, @SW_HIDE)

EndFunc

; ===============================================================================================================================
; Name...........: RestartShell
; Description....: Restart the current shell.
; Syntax.........: RestartShell()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func RestartShell()
	WriteLog("Restarting Shell...")
	While ProcessExists($g_sShellExe)
		ProcessClose($g_sShellExe)
	WEnd
EndFunc   ;==>RestartShell

; ===============================================================================================================================
; Name...........: SetMaxResolution
; Description....: Set the screen resolution to the maximum native resolution supported by the primary dispaly.
; Syntax.........: SetMaxResolution($bConfirm = False)
; Parameters.....: $bConfirm - Show a dialog box asking the user to confirm the resolution switched correctly.
; Return values..:
; Author.........: Homes32
; Remarks........:
; Related........:
; ===============================================================================================================================
Func SetMaxResolution($bConfirm = False)

	Local $aResolutions = GetNativeResolutions()

	Local $iWidth = $aResolutions[UBound($aResolutions) - 1][0]
	Local $iHeight = $aResolutions[UBound($aResolutions) - 1][1]
	Local $iDepth = $aResolutions[UBound($aResolutions) - 1][2]
	Local $iRefresh = $aResolutions[UBound($aResolutions) - 1][3]

	WriteLog("SetMaxResolution(): " & $iWidth & "x" & $iHeight & " " & $iDepth & "bit " & $iRefresh & "Hz")
	SetResolution("", $iWidth, $iHeight, $iDepth, $iRefresh, $bConfirm)

EndFunc   ;==>SetMaxResolution

; ===============================================================================================================================
; Name...........: SetSafeResolution
; Description....: Set a "Safe" screen resolution that should work on most monitors.
; Syntax.........: SetSafeResolution()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Called by Ctrl+Alt+A hotkey.
; Related........:
; ===============================================================================================================================
Func SetSafeResolution()

	SetResolution("", 800, 600, @DesktopDepth, @DesktopRefresh)

EndFunc   ;==>SetSafeResolution

; ===============================================================================================================================
; Name...........: ExecuteTaskMgr
; Description....: Execute Taskmgr.exe.
; Syntax.........: ExecuteTaskMgr()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Called by Ctrl+Alt+Del hotkey.
; Related........:
; ===============================================================================================================================
Func ExecuteTaskMgr()

	If FileExists("X:\Program Files\GoldenShell\golden-shell.exe") Then
		RunProgram('"X:\Program Files\GoldenShell\golden-shell.exe"', '--activity-monitor', 'X:\Program Files\GoldenShell', @SW_SHOWNORMAL)
	ElseIf FileExists("X:\Program Files\SystemInformer\SystemInformer.exe") Then
		RunProgram('"X:\Program Files\SystemInformer\SystemInformer.exe"', '', 'X:\Program Files\SystemInformer', @SW_SHOWNORMAL)
	Else
		RunProgram("Taskmgr.exe")
	EndIf

EndFunc   ;==>ExecuteTaskMgr

; ===============================================================================================================================
; Name...........: LaunchSystemInfo
; Description....: Launch the PhoenixPE System Information dialog.
; Syntax.........: LaunchSystemInfo()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Called by Win+Pause/Break hotkey.
; Related........:
; ===============================================================================================================================
Func LaunchSystemInfo()

	ShellExecute("AutoIt3.exe", "PhoenixPE.SysInfoGUI.au3", @ScriptDir)

EndFunc   ;==>LaunchSystemInfo

; ===============================================================================================================================
; Name...........: ViewDebugLog
; Description....: Launch the debug log in the default .log viewer.
; Syntax.........: ViewDebugLog()
; Parameters.....:
; Return values..:
; Author.........: Homes32
; Remarks........: Called by F12 hotkey during startup.
; Related........:
; ===============================================================================================================================
Func ViewDebugLog()

	ShellExecute($g_sLogFile)

EndFunc   ;==>ViewDebugLog