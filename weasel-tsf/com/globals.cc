#include <windows.h>
#include "globals.h"

namespace {
HINSTANCE& module_instance_slot() noexcept {
  constinit static HINSTANCE instance{};
  return instance;
}
LONG& module_reference_slot() noexcept {
  constinit static LONG count = -1;
  return count;
}
}  // namespace

void set_module_instance(HINSTANCE instance) noexcept {
  module_instance_slot() = instance;
}
HINSTANCE module_instance() noexcept {
  return module_instance_slot();
}
void dll_add_ref() noexcept {
  InterlockedIncrement(&module_reference_slot());
}
void dll_release() noexcept {
  InterlockedDecrement(&module_reference_slot());
}
LONG dll_ref_count() noexcept {
  return InterlockedCompareExchange(&module_reference_slot(), 0, 0);
}

// {A3F4CDED-B1E9-41EE-9CA6-7B4D0DE6CB0A}
static const GUID text_service_clsid = {
    0xa3f4cded,
    0xb1e9,
    0x41ee,
    {0x9c, 0xa6, 0x7b, 0x4d, 0xd, 0xe6, 0xcb, 0xa}};

// {3D02CAB6-2B8E-4781-BA20-1C9267529467}
static const GUID profile_guid = {
    0x3d02cab6,
    0x2b8e,
    0x4781,
    {0xba, 0x20, 0x1c, 0x92, 0x67, 0x52, 0x94, 0x67}};

// {341F9E3A-B8AD-499D-936C-48701E329FB2}
static const GUID lang_bar_item_button_guid = {
    0x341f9e3a,
    0xb8ad,
    0x499d,
    {0x93, 0x6c, 0x48, 0x70, 0x1e, 0x32, 0x9f, 0xb2}};

// {2AC87E79-3260-4B32-9DEA-F8390976C20B}
static const GUID display_attribute_input_guid = {
    0x2ac87e79,
    0x3260,
    0x4b32,
    {0x9d, 0xea, 0xf8, 0x39, 0x09, 0x76, 0xc2, 0x0b}};

const GUID input_mode_guid = {0x2C77A81E,
                              0x41CC,
                              0x4178,
                              {0xA3, 0xA7, 0x5F, 0x8A, 0x98, 0x75, 0x68, 0xE6}};
