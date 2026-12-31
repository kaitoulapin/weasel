#include "legacy/d2d.h"
#include "legacy/candidate_frame.h"
#include "legacy/d2d_layout_metrics.h"
#include "legacy/tip_device.h"

#include <gtest/gtest.h>
#include <wil/resource.h>
#include <thread>

namespace {
using namespace weasel;

TEST(GraphicsResources, ResizeReleaseReattachAndReset) {
  const auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  wil::unique_hwnd host(
      CreateWindowExW(0, L"STATIC", L"resource parity", WS_POPUP, 0, 0, 160, 90,
                      nullptr, nullptr, GetModuleHandleW(nullptr), nullptr));
  ASSERT_TRUE(host);
  ui_style style;
  style.font_face = L"Segoe UI";
  style.font_point = 14;
  D2D device(style);
  device.AttachWindow(host.get());
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.IsReady());
  ASSERT_TRUE(device.pTextFormat);
  ASSERT_FALSE(device.OnResize(0, 90));
  ASSERT_TRUE(device.IsReady());
  ASSERT_TRUE(SetWindowPos(host.get(), nullptr, 0, 0, 240, 140,
                           SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE));
  ASSERT_TRUE(device.OnResize(240, 140));
  DXGI_SWAP_CHAIN_DESC1 description{};
  ASSERT_TRUE(SUCCEEDED(device.swapChain->GetDesc1(&description)));
  EXPECT_EQ(description.Width, 240u);
  EXPECT_EQ(description.Height, 140u);
  const auto icon = LoadIconW(nullptr, IDI_APPLICATION);
  ASSERT_TRUE(icon);
  ASSERT_TRUE(device.BeginDraw());
  EXPECT_EQ(device.DrawIcon(nullptr, {0, 0, 32, 32}), S_FALSE);
  EXPECT_EQ(device.DrawIcon(icon, {0, 0, 32, 32}), S_OK);
  EXPECT_EQ(device.DrawIcon(icon, {40, 0, 72, 32}), S_OK);
  EXPECT_EQ(device.EndDraw(), S_OK);
  EXPECT_TRUE(SUCCEEDED(device.Present()));

  device.ReleaseWindowResources();
  EXPECT_FALSE(device.IsReady());
  EXPECT_FALSE(device.surface);
  EXPECT_FALSE(device.bitmap);
  EXPECT_FALSE(device.swapChain);
  DeviceResources::Get().Reset();
  EXPECT_FALSE(DeviceResources::Get().direct3dDevice);
  device.AttachWindow(host.get());
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.IsReady());
  ASSERT_TRUE(device.pTextFormat);
  EXPECT_TRUE(device.BeginDraw());
  EXPECT_EQ(device.EndDraw(), S_OK);
}

TEST(GraphicsResources, FactoryRecoveryRetainsActiveFontMeasurements) {
  const auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  wil::unique_hwnd host(CreateWindowExW(
      0, L"STATIC", L"font recovery fixture", WS_POPUP, 0, 0, 160, 90, nullptr,
      nullptr, GetModuleHandleW(nullptr), nullptr));
  ASSERT_TRUE(host);
  ui_style style;
  style.font_face = L"Segoe UI";
  style.font_point = 14;
  style.margin_x = style.margin_y = 8;
  ipc_context context;
  context.cinfo.candies.emplace_back(L"candidate");
  context.cinfo.labels.emplace_back(L"1");
  context.cinfo.comments.emplace_back();
  ipc_status status;
  status.composing = true;
  D2D device(style);
  device.AttachWindow(host.get());
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  const auto before =
      build_candidate_frame(context, status, style, false, {}, metrics, 1);
  ASSERT_TRUE(before);
  ASSERT_GT(before->model().layout().candidates[0].text.right,
            before->model().layout().candidates[0].text.left);
  // Recovery recreates the shared graphics factory; it does not necessarily
  // reinitialize unchanged style fonts on the following refresh.
  device.ApplyRecovery(graphics::RecoveryStage::Refresh,
                       DXGI_ERROR_DEVICE_REMOVED);
  ASSERT_TRUE(device.IsReady());
  const auto after = build_candidate_frame(context, status, style, false, {},
                                           metrics, 2, &*before);
  ASSERT_TRUE(after);
  EXPECT_EQ(before->model().layout(), after->model().layout());
}

TEST(GraphicsResources, RustTipRecoveryAndReattach) {
  const auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    graphics::drain_tip_deferred();
    graphics::reset_tip_shared();
  });
  wil::unique_hwnd host(CreateWindowExW(
      0, L"STATIC", L"Rust resource fixture", WS_POPUP, 0, 0, 160, 90, nullptr,
      nullptr, GetModuleHandleW(nullptr), nullptr));
  ASSERT_TRUE(host);
  ui_style style;
  style.font_face = L"Segoe UI";
  style.font_point = 14;
  ipc_context context;
  context.cinfo.candies.emplace_back(L"candidate");
  context.cinfo.labels.emplace_back(L"1");
  context.cinfo.comments.emplace_back();
  ipc_status status;
  status.composing = true;
  TipDevice device(style);
  ASSERT_TRUE(device.AttachWindow(host.get()));
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.IsReady());
  ASSERT_TRUE(device.HasFont());
  ASSERT_FALSE(device.OnResize(0, 90));
  ASSERT_TRUE(device.IsReady());
  ASSERT_TRUE(SetWindowPos(host.get(), nullptr, 0, 0, 240, 140,
                           SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE));
  ASSERT_TRUE(device.OnResize(240, 140));
  auto before = build_tip_frame(context, status, style, false, {}, device, 1);
  ASSERT_TRUE(before);
  ASSERT_GT(before->model().layout().candidates[0].text.right,
            before->model().layout().candidates[0].text.left);
  ASSERT_TRUE(device.DrawFrame(before->model(), false, -1, 1.f, -1));
  device.ApplyRecovery(graphics::RecoveryStage::Refresh,
                       DXGI_ERROR_DEVICE_REMOVED);
  ASSERT_TRUE(device.IsReady());
  auto after =
      build_tip_frame(context, status, style, false, {}, device, 2, &*before);
  ASSERT_TRUE(after);
  EXPECT_EQ(before->model().layout(), after->model().layout());
  device.ReleaseWindowResources();
  EXPECT_FALSE(device.IsReady());
  graphics::reset_tip_shared();
  ASSERT_TRUE(device.AttachWindow(host.get()));
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.IsReady());
  ASSERT_TRUE(device.HasFont());
  EXPECT_TRUE(device.DrawFrame(after->model(), false, -1, 1.f, -1));
}
TEST(GraphicsResources, SharedFactoriesAreApartmentLocal) {
  const auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto& local = DeviceResources::Get();
  const auto cleanup = wil::scope_exit([&] { local.Reset(); });
  ASSERT_TRUE(SUCCEEDED(local.EnsureInitialized()));
  const auto factory = local.d2Factory;
  bool independent = false;
  std::jthread worker([&] {
    const auto other_apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
    auto& other = DeviceResources::Get();
    const auto release = wil::scope_exit([&] { other.Reset(); });
    independent = &other != &local && SUCCEEDED(other.EnsureInitialized()) &&
                  other.d2Factory.Get() != factory.Get();
  });
  worker.join();
  EXPECT_TRUE(independent);
  EXPECT_EQ(local.d2Factory.Get(), factory.Get());
}
}  // namespace
