#pragma once
#include <winnt.h>   // for security attributes constants
#include <aclapi.h>  // for ACL
#include <wil/resource.h>

namespace weasel {
class SecurityAttribute {
 private:
  wil::unique_hlocal pd;
  SECURITY_ATTRIBUTES sa;
  void _Init();

 public:
  SecurityAttribute() { _Init(); }
  SECURITY_ATTRIBUTES* get_attr();
};
};  // namespace weasel
