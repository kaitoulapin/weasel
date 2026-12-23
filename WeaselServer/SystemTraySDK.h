// TrayIcon.h: interface for the CSystemTray class.
//
// Written by Chris Maunder (cmaunder@mail.com)
// Copyright (c) 1998.
//
// This code may be used in compiled form in any way you desire. This
// file may be redistributed unmodified by any means PROVIDING it is
// not sold for profit without the authors written consent, and
// providing that this notice and the authors name is included. If
// the source code in  this file is used in any commercial application
// then acknowledgement must be made to the author of this file
// (in whatever form you wish).
//
// This file is provided "as is" with no expressed or implied warranty.
//
// Expect bugs.
//
// Please use and enjoy. Please let me know of any bugs/mods/improvements
// that you have found/implemented and I will fix/incorporate them into this
// file.
//
//////////////////////////////////////////////////////////////////////

#pragma once

#include <windows.h>
#include <ShellAPI.h>

#ifdef NOTIFYICONDATA_V1_SIZE
#define SYSTEMTRAY_USEW2K
#else
#define NIIF_NONE 0
#endif

// Private tray implementation used by WeaselTrayIcon.
class CSystemTray {
 public:
  CSystemTray();
  virtual ~CSystemTray();

  BOOL Visible() const { return !m_bHidden; }
  BOOL Create(HINSTANCE hInst,
              HWND hParent,
              UINT uCallbackMessage,
              LPCTSTR szTip,
              HICON icon,
              UINT uID);
  BOOL SetIcon(HICON hIcon);
  BOOL SetIcon(LPCTSTR lpszIconName);
  BOOL SetIcon(UINT nIDResource);
  BOOL ShowIcon();
  BOOL AddIcon();
  BOOL RemoveIcon();
  BOOL ShowBalloon(LPCTSTR szText,
                   LPCTSTR szTitle = NULL,
                   DWORD dwIcon = NIIF_NONE,
                   UINT uTimeout = 10);
  BOOL SetTargetWnd(HWND hTargetWnd);
  HWND GetTargetWnd() const;
  UINT GetCallbackMessage() const;
  HWND GetSafeHwnd() const { return (this) ? m_hWnd : NULL; }

  virtual LRESULT OnTrayNotification(WPARAM uID, LPARAM lEvent);
  static LRESULT PASCAL WindowProc(HWND hWnd,
                                   UINT message,
                                   WPARAM wParam,
                                   LPARAM lParam);
  static CSystemTray* m_pThis;

 protected:
  void Initialise();
  void InstallIconPending();
  ATOM RegisterClass(HINSTANCE hInstance);
  virtual void CustomizeMenu(HMENU) {}

  NOTIFYICONDATA m_tnd;
  HINSTANCE m_hInstance;
  HWND m_hWnd;
  HWND m_hTargetWnd;
  BOOL m_bEnabled;
  BOOL m_bHidden;
  BOOL m_bRemoved;
  BOOL m_bShowIconPending;
  BOOL m_bWin2K;
  UINT m_uCreationFlags;

  static UINT m_nMaxTooltipLength;
  static const UINT m_nTaskbarCreatedMsg;

 public:
  LRESULT OnTaskbarCreated(WPARAM wParam, LPARAM lParam);
};
