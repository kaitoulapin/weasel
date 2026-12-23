// TrayIcon.cpp: implementation of the CSystemTray class.
//
// NON-MFC VERSION
//
// This class is a light wrapper around the windows system tray stuff. It
// adds an icon to the system tray with the specified ToolTip text and
// callback notification value, which is sent back to the Parent window.
//
// Updated: 21 Sep 2000 - Added GetDoWndAnimation - animation only occurs if the
// system
//                        settings allow it (Matthew Ellis). Updated the
//                        GetTrayWndRect function to include more fallback logic
//                        (Matthew Ellis)
//
// Updated: 4 Aug 2003 - Fixed bug that was stopping icon from being recreated
// when
//                       Explorer crashed
//                       Fixed resource leak in SetIcon
//						 Animate() now checks for empty
// icon list - Anton Treskunov 						 Added
// the virutal CustomizeMenu() method - Anton Treskunov
//
// 2007-11-14 GONG Chen - made modifications to enable Unicode support.
//
// Written by Chris Maunder (cmaunder@mail.com)
// Copyright (c) 1999-2003.
//
/////////////////////////////////////////////////////////////////////////////

#include <windows.h>
#include <tchar.h>
#include <commctrl.h>
#include "SystemTraySDK.h"

#ifndef ASSERT
#include <assert.h>
#define ASSERT assert
#endif

#ifndef _countof
#define _countof(x) (sizeof(x) / sizeof(x[0]))
#endif

#define TRAYICON_CLASS _T("TrayIconClass")

// The option here is to maintain a list of all TrayIcon windows,
// and iterate through them, instead of only allowing a single
// TrayIcon per application
CSystemTray* CSystemTray::m_pThis = NULL;

UINT CSystemTray::m_nMaxTooltipLength = 64;  // This may change...
const UINT CSystemTray::m_nTaskbarCreatedMsg =
    ::RegisterWindowMessage(_T("TaskbarCreated"));

//////////////////////////////////////////////////////////////////////
// Construction/Destruction
//////////////////////////////////////////////////////////////////////

CSystemTray::CSystemTray() {
  Initialise();
}

void CSystemTray::Initialise() {
  // If maintaining a list of all TrayIcon windows (instead of
  // only allowing a single TrayIcon per application) then add
  // this TrayIcon to the list
  m_pThis = this;

  memset(&m_tnd, 0, sizeof(m_tnd));
  m_bEnabled = FALSE;
  m_bHidden = TRUE;
  m_bRemoved = TRUE;

  m_bShowIconPending = FALSE;

  m_hTargetWnd = NULL;
  m_uCreationFlags = 0;

#ifdef SYSTEMTRAY_USEW2K
  OSVERSIONINFOEX osInfo = {0};
  osInfo.dwOSVersionInfoSize = sizeof(osInfo);
  osInfo.dwMajorVersion = 5;
  osInfo.dwPlatformId = VER_PLATFORM_WIN32_NT;
  DWORDLONG conditionMask = 0;
  conditionMask =
      VerSetConditionMask(conditionMask, VER_MAJORVERSION, VER_GREATER_EQUAL);
  conditionMask = VerSetConditionMask(conditionMask, VER_PLATFORMID, VER_EQUAL);
  m_bWin2K = VerifyVersionInfo(&osInfo, VER_MAJORVERSION | VER_PLATFORMID,
                               conditionMask);
#else
  m_bWin2K = FALSE;
#endif
}

ATOM CSystemTray::RegisterClass(HINSTANCE hInstance) {
  WNDCLASSEX wcex;

  wcex.cbSize = sizeof(WNDCLASSEX);

  wcex.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
  wcex.lpfnWndProc = (WNDPROC)WindowProc;
  wcex.cbClsExtra = 0;
  wcex.cbWndExtra = 0;
  wcex.hInstance = hInstance;
  wcex.hIcon = 0;
  wcex.hCursor = 0;
  wcex.hbrBackground = 0;
  wcex.lpszMenuName = 0;
  wcex.lpszClassName = TRAYICON_CLASS;
  wcex.hIconSm = 0;

  return RegisterClassEx(&wcex);
}

BOOL CSystemTray::Create(HINSTANCE hInst,
                         HWND hParent,
                         UINT uCallbackMessage,
                         LPCTSTR szToolTip,
                         HICON icon,
                         UINT uID) {
  // this is only for Windows 95 (or higher)
  OSVERSIONINFOEXW osInfo = {0};
  osInfo.dwOSVersionInfoSize = sizeof(osInfo);
  osInfo.dwMajorVersion = 4;
  DWORDLONG conditionMask = 0;
  conditionMask =
      VerSetConditionMask(conditionMask, VER_MAJORVERSION, VER_GREATER_EQUAL);
  m_bEnabled = VerifyVersionInfoW(&osInfo, VER_MAJORVERSION, conditionMask);
  if (!m_bEnabled) {
    ASSERT(FALSE);
    return FALSE;
  }

  m_nMaxTooltipLength = _countof(m_tnd.szTip);

  // Make sure we avoid conflict with other messages
  ASSERT(uCallbackMessage >= WM_APP);

  // Tray only supports tooltip text up to m_nMaxTooltipLength) characters
  ASSERT(_tcslen(szToolTip) <= m_nMaxTooltipLength);

  m_hInstance = hInst;

  RegisterClass(hInst);

  // Create an invisible window
  m_hWnd = ::CreateWindow(TRAYICON_CLASS, _T(""), WS_POPUP, CW_USEDEFAULT,
                          CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, NULL, 0,
                          hInst, 0);

  // load up the NOTIFYICONDATA structure
  // m_tnd.cbSize = sizeof(NOTIFYICONDATA);
  m_tnd.cbSize =
      NOTIFYICONDATA_V2_SIZE;  // 2012-01-05 GONG Chen, XP compatibility
  m_tnd.hWnd = (hParent) ? hParent : m_hWnd;
  m_tnd.uID = uID;
  m_tnd.hIcon = icon;
  m_tnd.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
  m_tnd.uCallbackMessage = uCallbackMessage;

  // 2007-11-14 GONG
  _tcsncpy_s(m_tnd.szTip, _countof(m_tnd.szTip), szToolTip,
             m_nMaxTooltipLength);

  m_bHidden = FALSE;
  m_hTargetWnd = m_tnd.hWnd;

  m_uCreationFlags =
      m_tnd.uFlags;  // Store in case we need to recreate in OnTaskBarCreate

  BOOL bResult = Shell_NotifyIcon(NIM_ADD, &m_tnd);
  m_bShowIconPending = m_bHidden = m_bRemoved = !bResult;

  return bResult;
}

CSystemTray::~CSystemTray() {
  RemoveIcon();
  if (m_hWnd)
    ::DestroyWindow(m_hWnd);
}

/////////////////////////////////////////////////////////////////////////////
// CSystemTray icon manipulation

BOOL CSystemTray::AddIcon() {
  if (!m_bRemoved)
    RemoveIcon();

  if (m_bEnabled) {
    m_tnd.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    if (!Shell_NotifyIcon(NIM_ADD, &m_tnd))
      m_bShowIconPending = TRUE;
    else
      m_bRemoved = m_bHidden = FALSE;
  }
  return (m_bRemoved == FALSE);
}

BOOL CSystemTray::RemoveIcon() {
  m_bShowIconPending = FALSE;

  if (!m_bEnabled || m_bRemoved)
    return TRUE;

  m_tnd.uFlags = 0;
  if (Shell_NotifyIcon(NIM_DELETE, &m_tnd))
    m_bRemoved = m_bHidden = TRUE;

  return (m_bRemoved == TRUE);
}

BOOL CSystemTray::ShowIcon() {
  if (m_bRemoved)
    return AddIcon();

  if (!m_bHidden)
    return TRUE;

#ifdef SYSTEMTRAY_USEW2K
  if (m_bWin2K) {
    m_tnd.uFlags = NIF_STATE;
    m_tnd.dwState = 0;
    m_tnd.dwStateMask = NIS_HIDDEN;
    Shell_NotifyIcon(NIM_MODIFY, &m_tnd);
  } else
#endif
    AddIcon();

  return (m_bHidden == FALSE);
}

BOOL CSystemTray::SetIcon(HICON hIcon) {
  if (!m_bEnabled)
    return FALSE;

  m_tnd.uFlags = NIF_ICON;
  m_tnd.hIcon = hIcon;

  if (m_bHidden)
    return TRUE;
  else
    return Shell_NotifyIcon(NIM_MODIFY, &m_tnd);
}

BOOL CSystemTray::SetIcon(LPCTSTR lpszIconName) {
  HICON hIcon = (HICON)::LoadImage(m_hInstance, lpszIconName, IMAGE_ICON, 0, 0,
                                   LR_LOADFROMFILE);

  if (!hIcon)
    return FALSE;
  BOOL returnCode = SetIcon(hIcon);
  ::DestroyIcon(hIcon);
  return returnCode;
}

BOOL CSystemTray::SetIcon(UINT nIDResource) {
  HICON hIcon = (HICON)::LoadImage(m_hInstance, MAKEINTRESOURCE(nIDResource),
                                   IMAGE_ICON, 0, 0, LR_DEFAULTCOLOR);

  BOOL returnCode = SetIcon(hIcon);
  ::DestroyIcon(hIcon);
  return returnCode;
}

//////////////////////////////////////////////////////////////////////////
//
// Function:    ShowBalloon
//
// Description:
//  Shows a balloon tooltip over the tray icon.
//
// Input:
//  szText: [in] Text for the balloon tooltip.
//  szTitle: [in] Title for the balloon.  This text is shown in bold above
//           the tooltip text (szText).  Pass "" if you don't want a title.
//  dwIcon: [in] Specifies an icon to appear in the balloon.  Legal values are:
//                 NIIF_NONE: No icon
//                 NIIF_INFO: Information
//                 NIIF_WARNING: Exclamation
//                 NIIF_ERROR: Critical error (red circle with X)
//  uTimeout: [in] Number of seconds for the balloon to remain visible.  Can
//            be between 10 and 30 inclusive.
//
// Returns:
//  TRUE if successful, FALSE if not.
//
//////////////////////////////////////////////////////////////////////////
// Added by Michael Dunn, November 1999
//////////////////////////////////////////////////////////////////////////

BOOL CSystemTray::ShowBalloon(LPCTSTR szText,
                              LPCTSTR szTitle /*=NULL*/,
                              DWORD dwIcon /*=NIIF_NONE*/,
                              UINT uTimeout /*=10*/) {
#ifndef SYSTEMTRAY_USEW2K
  return FALSE;
#else
  // Bail out if we're not on Win 2K.
  if (!m_bWin2K)
    return FALSE;

  // Verify input parameters.

  // The balloon tooltip text can be up to 255 chars long.
  //    ASSERT(AfxIsValidString(szText));
  ASSERT(lstrlen(szText) < 256);

  // The balloon title text can be up to 63 chars long.
  if (szTitle) {
    //        ASSERT(AfxIsValidString( szTitle));
    ASSERT(lstrlen(szTitle) < 64);
  }

  // dwBalloonIcon must be valid.
  ASSERT(NIIF_NONE == dwIcon || NIIF_INFO == dwIcon || NIIF_WARNING == dwIcon ||
         NIIF_ERROR == dwIcon);

  // The timeout must be between 10 and 30 seconds.
  ASSERT(uTimeout >= 10 && uTimeout <= 30);

  m_tnd.uFlags = NIF_INFO;
  _tcsncpy_s(m_tnd.szInfo, _countof(m_tnd.szInfo), szText, 256);
  if (szTitle)
    _tcsncpy_s(m_tnd.szInfoTitle, _countof(m_tnd.szInfoTitle), szTitle, 64);
  else
    m_tnd.szInfoTitle[0] = _T('\0');
  m_tnd.dwInfoFlags = dwIcon;
  m_tnd.uTimeout = uTimeout * 1000;  // convert time to ms

  BOOL bSuccess = Shell_NotifyIcon(NIM_MODIFY, &m_tnd);

  // Zero out the balloon text string so that later operations won't redisplay
  // the balloon.
  m_tnd.szInfo[0] = _T('\0');

  return bSuccess;
#endif
}

// Hatr added

// Change or retrive the window to send menu commands to
BOOL CSystemTray::SetTargetWnd(HWND hTargetWnd) {
  m_hTargetWnd = hTargetWnd;
  return TRUE;
}  // CSystemTray::SetTargetWnd()

HWND CSystemTray::GetTargetWnd() const {
  if (m_hTargetWnd)
    return m_hTargetWnd;
  else
    return m_tnd.hWnd;
}  // CSystemTray::GetTargetWnd()

UINT CSystemTray::GetCallbackMessage() const {
  return m_tnd.uCallbackMessage;
}

/////////////////////////////////////////////////////////////////////////////
// CSystemTray message handlers

// This is called whenever the taskbar is created (eg after explorer crashes
// and restarts. Please note that the WM_TASKBARCREATED message is only passed
// to TOP LEVEL windows (like WM_QUERYNEWPALETTE)
LRESULT CSystemTray::OnTaskbarCreated(WPARAM wParam, LPARAM lParam) {
  InstallIconPending();
  return 0L;
}

LRESULT CSystemTray::OnTrayNotification(WPARAM wParam, LPARAM lParam) {
  // Return quickly if its not for this tray icon
  if (wParam != m_tnd.uID)
    return 0L;

  HWND hTargetWnd = GetTargetWnd();
  if (!hTargetWnd)
    return 0L;

  // Clicking with right button brings up a context menu
  if (LOWORD(lParam) == WM_RBUTTONUP) {
    HMENU hMenu = ::LoadMenu(m_hInstance, MAKEINTRESOURCE(m_tnd.uID));
    if (!hMenu)
      return 0;

    HMENU hSubMenu = ::GetSubMenu(hMenu, 0);
    if (!hSubMenu) {
      ::DestroyMenu(hMenu);  // Be sure to Destroy Menu Before Returning
      return 0;
    }

    // Make chosen menu item the default (bold font)
    ::SetMenuDefaultItem(hSubMenu, 0, TRUE);

    CustomizeMenu(hSubMenu);

    // Display and track the popup menu
    POINT pos;
    GetCursorPos(&pos);

    ::SetForegroundWindow(m_tnd.hWnd);
    ::TrackPopupMenu(hSubMenu, 0, pos.x, pos.y, 0, hTargetWnd, NULL);

    // BUGFIX: See "PRB: Menus for Notification Icons Don't Work Correctly"
    ::PostMessage(m_tnd.hWnd, WM_NULL, 0, 0);

    DestroyMenu(hMenu);
  } else if (LOWORD(lParam) == WM_LBUTTONDBLCLK) {
    // double click received, the default action is to execute default menu item
    ::SetForegroundWindow(m_tnd.hWnd);

    HMENU hMenu = ::LoadMenu(m_hInstance, MAKEINTRESOURCE(m_tnd.uID));
    if (!hMenu)
      return 0;

    HMENU hSubMenu = ::GetSubMenu(hMenu, 0);
    if (!hSubMenu) {
      ::DestroyMenu(hMenu);
      return 0;
    }
    UINT uItem = ::GetMenuItemID(hSubMenu, 0);
    DestroyMenu(hMenu);

    ::PostMessage(hTargetWnd, WM_COMMAND, uItem, 0);
  }

  return 1;
}

// This is the global (static) callback function for all TrayIcon windows
LRESULT PASCAL CSystemTray::WindowProc(HWND hWnd,
                                       UINT message,
                                       WPARAM wParam,
                                       LPARAM lParam) {
  // The option here is to maintain a list of all TrayIcon windows,
  // and iterate through them. If you do this, remove these 3 lines.
  CSystemTray* pTrayIcon = m_pThis;
  if (pTrayIcon->GetSafeHwnd() != hWnd)
    return ::DefWindowProc(hWnd, message, wParam, lParam);

  // Taskbar has been recreated - all TrayIcons must process this.
  if (message == CSystemTray::m_nTaskbarCreatedMsg)
    return pTrayIcon->OnTaskbarCreated(wParam, lParam);

  // Is the message from the icon for this TrayIcon?
  if (message == pTrayIcon->GetCallbackMessage())
    return pTrayIcon->OnTrayNotification(wParam, lParam);

  // Message has not been processed, so default.
  return ::DefWindowProc(hWnd, message, wParam, lParam);
}

void CSystemTray::InstallIconPending() {
  // Is the icon display pending, and it's not been set as "hidden"?
  if (!m_bShowIconPending || m_bHidden)
    return;

  // Reset the flags to what was used at creation
  m_tnd.uFlags = m_uCreationFlags;

  // Try and recreate the icon
  m_bHidden = !Shell_NotifyIcon(NIM_ADD, &m_tnd);

  // If it's STILL hidden, then have another go next time...
  m_bShowIconPending = !m_bHidden;

  ASSERT(m_bHidden == FALSE);
}
