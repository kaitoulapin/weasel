#pragma once
#include "Layout.h"
#include "weasel_layout_bridge.h"

namespace weasel {

class StandardLayout : public Layout {
 public:
  StandardLayout(const UIStyle& style,
                 const Context& context,
                 const Status& status,
                 layout_metrics& metrics)
      : Layout(style, context, status, metrics) {
    _pageEnabled = (_style.prevpage_color & 0xff000000) &&
                   (_style.nextpage_color & 0xff000000);
    RecalculateSizes();
  }
  virtual void DoLayout() = 0;
  virtual SIZE& GetContentSize() { return _contentSize; };
  void RecalculateSizes();
  virtual RECT& GetPreeditRect() { return _preeditRect; };
  virtual RECT& GetAuxiliaryRect() { return _auxiliaryRect; };
  virtual RECT& GetHighlightRect() { return _highlightRect; };
  virtual RECT& GetCandidateLabelRect(int id) {
    return _candidateLabelRects[id];
  };
  virtual RECT& GetCandidateTextRect(int id) {
    return _candidateTextRects[id];
  };
  virtual RECT& GetCandidateCommentRect(int id) {
    return _candidateCommentRects[id];
  };
  virtual RECT& GetCandidateRect(int id) { return _candidateRects[id]; }
  virtual RECT& GetStatusIconRect() { return _statusIconRect; };
  virtual RECT& GetContentRect() { return _contentRect; };
  virtual RECT& GetPrepageRect() { return _prePageRect; };
  virtual RECT& GetNextpageRect() { return _nextPageRect; };
  virtual const TextRange& GetPreeditRange() const { return _range; };
  virtual bool IsInlinePreedit() const;
  virtual bool ShouldDisplayStatusIcon() const;

  virtual const corner_rounding& GetRoundInfo(int id) {
    return _roundInfo[id];
  };
  virtual const corner_rounding& GetTextRoundInfo() { return _textRoundInfo; };
  // Precomputed preedit sub-rectangles for optimization
  virtual RECT& GetPreeditBeforeRect() { return _preeditBeforeRect; };
  virtual RECT& GetPreeditHiliteRect() { return _preeditHiliteRect; };
  virtual RECT& GetPreeditAfterRect() { return _preeditAfterRect; };
  virtual RECT& GetAuxBeforeRect() { return _auxBeforeRect; };
  virtual RECT& GetAuxHiliteRect() { return _auxHiliteRect; };
  virtual RECT& GetAuxAfterRect() { return _auxAfterRect; };

 protected:
  // Native measurement is complete before entering the value-only Rust solver.
  [[nodiscard]] layout_data::PlacementOptions placement_options(
      int width,
      int height,
      int base_offset,
      int minimum_text_width = 0,
      int minimum_comment_width = 0) const;
  enum class placement_kind { horizontal, vertical, vertical_text };
  [[nodiscard]] layout_data::Placement place_candidates(
      const layout_data::PlacementOptions& options,
      placement_kind kind) const;
  void apply_placement(const layout_data::Placement& placement);
  void relocate_vertical_text_header(const layout_data::Placement& placement);

  bool _IsHighlightOverCandidateWindow(const RECT& rc);
  void _PrepareRoundInfo(const layout_data::Placement& placement);
  SIZE _GetPreeditSize(const Text& text);
  void _UpdateStatusIconLayout(int& width, int& height);
  void _CalcPageIndicator(bool vertical_text_layout, int& pgw, int& pgh);
  void _PrecomputePreeditRects(const RECT& baseRect,
                               const Text& text,
                               RECT& beforeRect,
                               RECT& hiliteRect,
                               RECT& afterRect);
  int _CalcMarkMetrics(bool vertical_text_layout);
  // page indicator uses pre/next glyphs, implemented in StandardLayout
  [[nodiscard]] layout_data::ChromeOptions chrome_options(bool vertical) const;
  void layout_page_buttons(bool vertical, int pgw, int pgh);
  void _LayoutInlineRect(const SIZE& size,
                         bool vertical_text_layout,
                         bool is_preedit,
                         int pgw,
                         int pgh,
                         int base_coord,
                         int& width,
                         int& height,
                         RECT& rect);

  TextRange _range;
  SIZE _contentSize{};
  RECT _preeditRect{}, _auxiliaryRect{}, _highlightRect{};
  RECT _candidateRects[max_candidate_count]{};
  RECT _candidateLabelRects[max_candidate_count]{};
  RECT _candidateTextRects[max_candidate_count]{};
  RECT _candidateCommentRects[max_candidate_count]{};
  RECT _statusIconRect{};
  RECT _bgRect{};
  RECT _contentRect{};

  corner_rounding _roundInfo[max_candidate_count];
  corner_rounding _textRoundInfo;

  RECT _prePageRect{};
  RECT _nextPageRect{};
  // Precomputed preedit sub-rectangles for optimization
  RECT _preeditBeforeRect{}, _preeditHiliteRect{}, _preeditAfterRect{};
  RECT _auxBeforeRect{}, _auxHiliteRect{}, _auxAfterRect{};

  // Cached sizes
  SIZE _preeditSize{};
  SIZE _auxSize{};
  SIZE _pagePrevSize{};
  SIZE _pageNextSize{};

  // Cached candidate sizes
  std::vector<SIZE> _candidateLabelSizes;
  std::vector<SIZE> _candidateTextSizes;
  std::vector<SIZE> _candidateCommentSizes;

  // Style-owned line boxes for horizontally written candidates, shared by every
  // row.
  text_line_metrics _candidateLabelLineMetrics{0, 0};
  text_line_metrics _candidateTextLineMetrics{0, 0};
  text_line_metrics _candidateCommentLineMetrics{0, 0};

  SIZE _markTextSize{};

  bool _pageEnabled;

  static const std::wstring _pre;
  static const std::wstring _next;
};
}  // namespace weasel
