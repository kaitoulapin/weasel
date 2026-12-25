#pragma once
#include "layout_metrics.h"
#include <WeaselIPCData.h>
#include <vector>
#include <memory>

namespace weasel {

class Layout {
 public:
  Layout(const UIStyle& style,
         const Context& context,
         const Status& status,
         layout_metrics& metrics);
  virtual ~Layout() = default;
  virtual void DoLayout() = 0;
  virtual SIZE& GetContentSize() = 0;
  virtual RECT& GetPreeditRect() = 0;
  virtual RECT& GetAuxiliaryRect() = 0;
  virtual RECT& GetHighlightRect() = 0;
  virtual RECT& GetCandidateLabelRect(int id) = 0;
  virtual RECT& GetCandidateTextRect(int id) = 0;
  virtual RECT& GetCandidateCommentRect(int id) = 0;
  virtual RECT& GetCandidateRect(int id) = 0;
  virtual RECT& GetStatusIconRect() = 0;
  virtual RECT& GetContentRect() = 0;
  virtual RECT& GetPrepageRect() = 0;
  virtual RECT& GetNextpageRect() = 0;
  virtual const TextRange& GetPreeditRange() const = 0;
  virtual bool IsInlinePreedit() const = 0;
  virtual bool ShouldDisplayStatusIcon() const = 0;
  virtual const corner_rounding& GetRoundInfo(int id) = 0;
  virtual const corner_rounding& GetTextRoundInfo() = 0;
  // Precomputed preedit sub-rectangles for optimization
  virtual RECT& GetPreeditBeforeRect() = 0;
  virtual RECT& GetPreeditHiliteRect() = 0;
  virtual RECT& GetPreeditAfterRect() = 0;
  virtual RECT& GetAuxBeforeRect() = 0;
  virtual RECT& GetAuxHiliteRect() = 0;
  virtual RECT& GetAuxAfterRect() = 0;

  int offsetX = 0;
  int offsetY = 0;
  int mark_width = 4;
  int mark_gap = 8;
  int mark_height = 0;
  int real_margin_x;
  int real_margin_y;
  UIStyle _style;
  layout_metrics& _metrics;

 protected:
  const int status_icon_size;
  const Context& _context;
  const Status& _status;
  const std::vector<Text>& candidates;
  const std::vector<Text>& labels;
  const std::vector<Text>& comments;
  const int id;
  const int candidates_count;
  const int labelFontValid;
  const int textFontValid;
  const int cmtFontValid;
};

}  // namespace weasel
