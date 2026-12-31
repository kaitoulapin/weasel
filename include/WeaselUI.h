#pragma once
#include <WeaselIPCData.h>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <windows.h>
#include <wrl.h>

namespace weasel {
using namespace Microsoft::WRL;

template <typename T>
using an = std::shared_ptr<T>;
template <typename T>
using the = std::unique_ptr<T>;
typedef std::function<
    void(size_t* const, size_t* const, bool* const, bool* const)>
    UICallbackFunc;

class WeaselPanel;
struct ui_model;
class UI {
 public:
  UI();
  virtual ~UI();
  UI(const UI&) = delete;
  UI& operator=(const UI&) = delete;
  // 创建输入法界面
  bool Create(HWND parent, bool preview_mode = false);
  // 销毁界面
  void Destroy(bool full = false);
  // 界面显隐
  void Show();
  void Hide();
  void ShowWithTimeout(size_t millisec);
  BOOL IsCountingDown() const;
  BOOL IsShown() const;
  // 重绘界面
  void Refresh();
  void set_vello_requested(bool enabled, std::string_view gpu_backend);
  // Reattach an undragged preview window to its parent dialog.
  void RepositionPreview();
  // 置输入焦点位置（光标跟随时移动候选窗）但不重绘
  void UpdateInputPosition(RECT const& rc);
  // 更新界面显示内容
  void Update(ipc_context const& ctx, ipc_status const& status);
  ipc_context& ctx();
  ipc_status& status();
  ui_style& style();
  ui_style& ostyle();
  bool GetIsReposition();
  UICallbackFunc& uiCallback();
  void SetUICallBack(const UICallbackFunc& func);
  bool& InServer();
  HWND hwnd();

 private:
  std::shared_ptr<ui_model> model_;
  std::shared_ptr<WeaselPanel> panel_;
};
}  // namespace weasel
