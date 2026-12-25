#include "../../WeaselUI/d2d.h"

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
  UIStyle style;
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
