# Changelog

Changes that matter to people who use `pave`, the Rust crate or the npm package. `docs/release.md` says how a release is made.

## Unreleased

- PAVE no longer flags a small bold form-field sub-caption (strictly smaller than the body paragraph below it and sitting tightly directly underneath a visible interactive `/Widget` box, such as `"Don’t enter all zeros"` under a PIN input) as an untagged heading (`heading-text/in-paragraph` and `heading-text/in-text`), while still flagging body-sized and larger headings below form fields.
- PAVE also detects bold or larger section headings trapped inside multi-column `P` elements that merge horizontally disjoint columns on the same visual row (`heading-text/in-text`), reporting exact column bounds when independent multi-section column flow is present while leaving two-column tables with top-row-only headers and numeric value columns quiet.
- PAVE also detects same-line split headings whose left heading element holds a standalone section or part designator (such as `Part I`, `Part I-A`, `Section 2.`, or `1.`) separated by a badge or tab gap (`<= 3x` line height) from its substantive title in a sibling same-level heading (`heading-text/split`), while leaving side-by-side part headers (`Part I` / `Part II`), non-prefix column headings, wide-gap columns, non-designator two-word headings (`Part Time`), and unified headings quiet.
- PAVE warns when a composite icon or warning sign is constructed from overlapping symbol glyphs (such as a large geometric symbol `▲`, `○`, or `●` with a contrasting or interior glyph `!`, `i`, or `?` painted on top) tagged as separate text elements without a `Figure`, `/Alt`, or `/ActualText` (`drawn-icon/stacked-glyphs`), while leaving `Figure`-tagged icons, `/ActualText`-wrapped icons, artifacted backdrops, adjacent non-overlapping symbols, and same-colour solid overlaps quiet.
- PAVE warns when stroked or hollow square check boxes are drawn as vector shapes beside text inside tagged text elements without a form field, `Figure`, `/Alt`, or `/ActualText`, and at least one box is visually checked while a sibling box is unchecked (`drawn-checkbox/no-alternative`), while leaving interactive `/Widget` fields, `Figure` with `/Alt`, `Span` with `/ActualText`, decorative all-unchecked square bullets, and boxed letters or numerals quiet.
- PAVE also warns when an inline external URI link (up to three lines, non-URL/non-domain prose text) has no colour, underline, border, `/AP` appearance, or font-style cue distinguishing it from adjacent same-line plain text (`link-color/unstyled`), deduplicating wrapped links per `Link` element while leaving internal `GoTo` cross-references, wrapped literal URLs, bare domain names, custom `/AP` link appearances, standalone lines, and uniformly plain lists quiet.
- PAVE warns when a PDFDocEncoding `/Alt` or `/ActualText` string contains Windows-1252 control-range bytes (`0x80`–`0x99`) that decode to unrelated characters (such as `™` instead of `’`, `Ł` instead of `•`, or `Œ` instead of `–`) while the element's own visible page text carries the intended Windows-1252 character (`actual-text/encoding`), while leaving UTF-16BE/UTF-8 strings, valid PDFDocEncoding characters, legitimate symbols appearing in the visible text, and figures without visible text quiet.
- PAVE warns when an external URI link inside a list (`L`) has no colour, underline, border, or font-style cue distinguishing it from adjacent plain text while a majority (`>= 2`) of sibling external URI links in the same list are visually styled (`link-color/unstyled`), while leaving uniformly plain link lists, internal `GoTo` cross-references, literal URL text, and links with visible annotation borders quiet.
- PAVE also detects centered single-line all-caps section headings directly above full-width left-aligned mixed-case body prose in uniform-weight documents that lack heading tags (`heading-text/in-paragraph`), while leaving repeated headers, left-aligned all-caps lines, single-word stamps, period-terminated notices, continuation headers, and all-caps blocks above all-caps text quiet.
- PAVE also flags a plain regular-weight dark closing sentence (`<= 13 pt`) tagged as `H2`–`H6` directly under a strictly larger styled higher-level heading in documents with no non-heading body paragraphs (`heading-text/paragraph`), while keeping documents whose headings end with a full stop quiet.
- PAVE warns when tagged non-artifact prose has a thin horizontal strikethrough line drawn across the vertical middle of its letters without `/ActualText` or `/Alt` replacement semantics (`struck-text/unmarked`), while leaving underlines, overlines, elements or spans with replacement text, `Code`/`Figure`/`Formula`/`Artifact` content, wide divider rules, hatched patterns, and lines drawn behind text quiet.
- PAVE also detects larger untagged headings inside mixed container elements (`heading-text/in-text`) when at least two consecutive lines of untagged non-artifact regular body prose sit directly underneath in the same column, while leaving same-size bold labels, artifacted lines, single untagged lines, and bold untagged lines quiet.
- PAVE coalesces contiguous single-row left-to-right text runs of the same element that jump backwards in X and interlock inside words without column gaps into one visual line, so untagged headings split into out-of-order character runs (such as small-caps capitals emitted before surrounding letters) are reconstructed in visual order and detected by `heading-text/in-paragraph` while multi-column rows tagged right-to-left, captions, and period-terminated sentences stay quiet.
- PAVE also detects untagged two-cell bold section-marker headings (such as `A.` beside a bold title) above indented narrative rows and trailing bold headings with regular parenthetical qualifiers at the bottom of a single-column layout table directly above a sibling multi-row table (`heading-text/in-paragraph`), while leaving colon-terminated parenthetical labels, single-row sibling tables, non-marker word prefixes, and markers above short `N/A` answers quiet.
- PAVE also detects multi-page strictly ascending bold or larger numbered structural section heading series (such as `Amendment 1`, `Amendment 2`, ..., `Amendment 101`, `Article N`, `Section N`, `Chapter N`, or `Annex N`) above subtitle lines and multi-row tables or prose in documents without heading tags (`heading-text/in-paragraph`), while leaving figure/table captions, single-page label lists, repeated headers, and rows with same-line peer metadata quiet.
- PAVE also detects untagged period-terminated single-sentence bold page-1 display titles above multi-line regular body prose, and larger bold question headings directly above standalone clickable link paragraphs (`heading-text/in-paragraph`), while leaving multi-sentence notices, body-sized bold sentences, linked questions, and questions above short links quiet.
- PAVE no longer merges a large display masthead title with smaller horizontally disjoint metadata sitting to its right on the same row inside one container element, so untagged page-1 form titles such as `"2013 Form 1040-V"` are detected by `heading-text/in-text` while drop caps, inline subtitles, and same-size column rows stay quiet.
- PAVE warns when a headerless two-column key-value table tags its left column of bold colon-terminated row labels as `TD` instead of `TH` (`header-cells/row-column`), while leaving tables with existing `TH` headers, regular-weight label columns, multi-column tables, and short two-row grids quiet.
- PAVE reports `tagged-image/no-alternative` once per page that contains an image outside `Figure` without alternative text, rather than only on the first page of a multi-page container element.
- PAVE also detects untagged page-1 document titles and bold section headings placed inside headerless layout tables (`heading-text/in-paragraph`), while leaving data tables with `TH` headers, multi-column header rows, and ordinary table cells quiet.
- PAVE reports `unicode-mapping/private-use` when a symbol-encoded TrueType glyph with visible outlines maps to `U+F020` (for example a Symbol or Wingdings glyph whose Private Use codepoint was shifted into the space slot), while leaving genuine empty space glyphs quiet.
- PAVE also detects hanging-indent paragraph boundaries inside a single paragraph element (an indented sentence-ending line followed by an outdented sentence-starting line whose continuation returns to the hanging indent, as in transcript appearances or bibliography entries) in `paragraph-text/several`, while leaving centered lines, right-aligned blocks, and properly separated paragraphs quiet.
- PAVE warns when mathematical formulas typeset with math fonts, mathematical Unicode operators, or Unicode Mathematical Alphanumeric Symbols are tagged as plain text instead of `Formula` (`math-tagging/plain-text`), while leaving `Formula`-tagged equations, ordinary prose, chemical/unit expressions, and single inline symbols quiet.
- PAVE scopes localized XObject content-stream decode errors to their enclosing marked-content sequence instead of suppressing `tagged-drawing/no-figure` and `tagged-image/no-alternative` across every unrelated tagged element on the page, while still treating elements whose own sequence failed to decode as unread.
- PAVE warns when a container tags compact stacked field labels all before their larger paired values (`reading-order/labels-before-values`), while leaving interleaved label-value pairs, two-column tables, and unrelated prose quiet.
- PAVE also detects a sentence-ending line combined inside the same `P` element with a following bold or outdented checkbox or radio-button label (`paragraph-text/several`), while leaving plain wrapped hints, same-weight aligned options, and properly separated paragraphs quiet.
- PAVE also detects untagged multi-column fillable form grids whose bold column headers sit above aligned repeating row labels and fillable lines or fields outside a `Table` element (`table-tagging/paragraphs`), while leaving properly tagged `Table` elements, two-row forms, non-tabular prose, and single-column field stacks quiet.
- PAVE also detects untagged detached aligned numbered lists (`1.`..`N.`) and step lists (`Step 1`..`Step N`) whose markers sit in standalone paragraphs aligned in a column beside separate description paragraphs (`list-tagging/paragraphs`), while leaving two-item pairs, non-aligned markers, section headings, and properly tagged `L` lists quiet.
- PAVE warns when smaller bottom-of-page footnotes matching an in-text superscript footnote callout on the same page, or bottom-of-table footnote blocks starting with a superscript or note marker, are tagged as plain paragraphs or table rows instead of `Note`/`FENote` (`note-tagging/untagged`), while leaving properly tagged `Note`/`FENote` elements, mathematical exponents, units, and ordinary numbered lists quiet.
- PAVE also recognises upright relative font-weight steps of at least 200 (such as Light 300 to Medium 500 or Regular 400 to SemiBold 600, inferred from `/FontWeight` or non-italic font name suffixes) when detecting untagged headings (`heading-text/in-paragraph` and `heading-text/in-text`), while keeping italic/oblique medium and semibold text quiet.
- PAVE also flags short form symbol legends (such as `* = required`) and plain body-sized regular-weight closing sentences with no subsequent section content tagged as headings (`heading-text/paragraph`), while leaving bold or larger closing headings, sentence headings followed by body content, and real section headings quiet.
- PAVE also detects a wide vertical break (`>= 1.8` line heights and `>= 1.5x` the usual nearby line spacing) after a sentence ending before a bare first numbered item (`1.`, `1)`, or `(1)`) inside the same paragraph element (`paragraph-text/several`), while leaving normal tight line spacing and non-first numbers quiet.
- PAVE also warns when four or more vertically stacked single-line rasterized-text `P` paragraphs (directly or inside `Div`/`Textbox` wrappers) in the same horizontal column are tagged mostly from the bottom to the top of the page (`reading-order/upwards`), while leaving top-to-bottom stacks, upward `Figure` stacks, and tall multi-line image paragraphs quiet.
- PAVE also detects two-page running headers tagged as body content (`running-header/tagged`) when the exact same top-margin header text repeats at the same vertical band on both pages alongside consecutive small margin page numbers (`N` and `N+1`), while leaving standalone two-page titles, headers without consecutive page numbers, and repeated body lines quiet.
- PAVE warns when every tagged heading element in a document is empty (`heading-start/empty`), pointing at the first heading while ignoring headings that carry visible or unmapped glyphs, `/Alt`, `/ActualText`, figures, paths, forms, or unread page content.
- PAVE no longer flags standalone large paragraphs whose bounding box is covered (`>= 80%`) by a `Link` annotation as untagged headings (`heading-text/in-paragraph`), while still flagging unlinked and partially linked heading-styled paragraphs.
- PAVE no longer flags XML namespace URIs introduced in prose (such as `namespace of http://...`, `namespace URI: http://...`, or `xmlns "http://..."`) as unlinked web addresses (`url-text/no-link`), while still flagging navigable URLs mentioned alongside the word `namespace`.
- PAVE reduces four false-positive edge cases across form fields, headings, body artifacts, and reading order: choice/text fields whose `/TU` matches the visible adjacent label (`field-name-quality/placeholder`), stacked headings above a multi-column header row (`heading-text/split`), overprinted near-zero-advance artifact logo fonts (`artifact-text/in-body`), and vector diagram pages whose tagged blocks are all short underscore identifiers (`reading-order/upwards`).
- PAVE no longer flags long numbered FAQ headings that contain a question followed by a clarifying example among sibling question headings (`heading-text/paragraph`), nor bold print-form checkbox option labels sitting immediately to the right of a drawn square checkbox above an explanation inside the same element (`heading-text/in-text`), while still flagging overlong non-FAQ headings and bold lead-ins beside tiny filled bullets.
- PAVE no longer mistakes top-of-slide display titles with parenthesized sub-series counters (such as `"Topic (2 of 6)"` where the series total is smaller than the deck's page count) or display headings above isolated body numerals/drop caps for repeated running headers (`running-header/tagged`), while still flagging genuine tagged running headers and full-document `(N of M)` page-count footers.
- PAVE fixes an inverted axis-aligned rectangular clip check in the content walker so wide rectangular clips no longer attach unnecessary clip outlines; opaque shapes under rectangular clips now accurately occlude covered low-contrast text (`text-contrast/artifact` and `text-contrast/below-aa`) while speeding up page scanning.
- PAVE no longer flags blank all-white full-page raster images as scanned pages needing OCR (`scanned-page/no-text`), decoding candidate XObject and inline rasters under a bounded byte budget and skipping pages whose covering images are purely white or transparent while still flagging pages with actual scanned content.
- PAVE warns when a `Figure` element contains a tabular grid of real PDF text (either a multi-row, multi-column aligned grid of cells or an orthogonal ruled grid of horizontal and vertical rules) instead of `Table`, `TR`, `TH`, and `TD` tags (`table-tagging/in-figure`), while leaving charts, flowcharts, diagrams with curves or diagonal arrows, figures with few cells, and normal `Table` elements quiet.
- PAVE also warns when a floating multi-line side callout box (`Sect`, `Div`, or `Aside`) is anchored mid-sequence between uniformly spaced single-line sibling paragraphs in a horizontally disjoint column while extending vertically below the following line (`reading-order/sidebar`), while leaving side boxes read after the list, notes aligned beside a single line, and boxes at large section breaks quiet.
- PAVE warns when a regular multi-column table with header cells uses two or more full-width bold spanning `TD` rows to label groups of regular-weight data rows instead of tagging them as `TH` (`header-cells/group-row`), while leaving spanning `TH` group rows, regular-weight spanning note rows, `Total`/`Subtotal`/`Note` summary rows, and single-banner tables quiet.
- PAVE also locates bold or larger standalone left-gutter structural section headings (three or more strictly ordered `Section N`, `Part N`, `Article N`, or `Chapter N` labels stacked in a narrow left column beside substantial right-hand form or prose content in documents without heading tags, `heading-text/in-paragraph`), while leaving regular-weight labels, tight lookup rows, two-item columns, and out-of-order numbers quiet.
- PAVE also detects isolated centered bare bottom-margin page numbers on short (1–2 page) documents when they sit directly above a single short centered non-sentence footer line with a clear gap above (`running-header/page-number`), while leaving bare digits above sentences, left-aligned digits above left-aligned footers, and crowded bottom lines quiet.
- PAVE also locates standalone regular-weight body-sized section headings distinguished by a vivid chromatic colour directly above multi-line body prose in the document's usual text colour (`heading-text/in-paragraph` and `heading-text/in-text`, including unmapped non-heading container elements), while leaving achromatic gray text, `Link` elements and link annotations, URLs and email addresses, uniform-colour callouts, side-by-side labels, smaller captions, and colon-terminated labels quiet.
- PAVE also warns when four or more consecutive left-aligned single-line standalone questions (starting with a capital letter, containing at least four words, and ending with a question mark) are combined inside one paragraph element (`paragraph-text/several`), while leaving prose containing fewer questions, wrapped multi-line questions, and numbered list items quiet.
- PAVE also locates standalone bold period-terminated step and section headings directly above regular body prose beginning with a matching sub-step (`heading-text/in-paragraph`), as well as bold ALL-CAPS numbered section list items ending in a period immediately before a sibling list of matching sub-sections (`heading-text/in-list`), while leaving period-terminated sentences without matching sub-steps, mismatched step numbers, sub-step lines, and same-level sibling lists quiet.
- PAVE also locates standalone bold section headings placed inside wide shaded banner bars directly above regular-weight body or inline form prose (`heading-text/in-paragraph`) in documents without heading tags, while leaving white boxes, unfilled stroked borders, multi-column shaded header bars, tall shaded panels, and bottom banners without text below them quiet.
- PAVE also locates standalone regular-weight body-sized underlined subsection headings directly above aligned multi-line body prose (`heading-text/in-paragraph`), while leaving underlined `Link` elements and link annotations, URLs and email addresses, full-width horizontal divider rules, underlined body prose, single-line labels, and repeated margin headers quiet.
- PAVE also warns when four or more consecutive aligned multi-word prose lines inside a non-`P` container element (such as `Part`, `Sect`, or `Div`) are tagged strictly from the bottom to the top of the page (`reading-order/upwards`), while leaving normal top-to-bottom prose, short chart/axis labels, multi-column rows, and three-line fragments quiet.
- PAVE also detects shorter single-line comma-terminated clauses (`>= 20` characters and `>= 4` words) split across consecutive paragraphs when the immediately following paragraph begins with a lowercase word, has at least four words, ends a sentence, and would overflow the first line (`paragraph-text/split`), while leaving short address lines, colon-led labels, non-sentence fragments, and lines with spare horizontal room quiet.
- PAVE also splits a bold heading line from immediately following regular-weight multi-line body prose inside the same element (`heading-text/in-text`) even when small form captions lower the document's usual text size or the heading is centered above left-aligned prose, while leaving bold lead-ins above single-line labels, smaller bold captions, and regular-weight text quiet.
- PAVE also warns when an indented continuation or note paragraph sits between two sibling bulleted `L` lists sharing the same bullet character and aligned at the same outer list column (`list-tagging/continuation`), while leaving normal margin paragraphs, colon-ended list introductions, and mismatched bullet styles quiet.
- PAVE warns when a substantial single-page `Figure` sits visually between two tagged headings in the same horizontal column yet is tagged after the later heading and at least one body block below it (`reading-order/figure-section`), while leaving in-order figures, top-of-page floats, side-column figures, and figures inside tables or notes quiet.
- PAVE also locates bold multi-word untagged headings in documents without heading tags (`heading-text/in-paragraph`) when their immediate visual body paragraph was tagged earlier in the structure tree, while leaving titled cover pages, short labels, repeated banners, and paragraphs without visual body text below them quiet.
- PAVE also detects untagged sequentially numbered lists (`list-tagging/paragraphs`) whose paragraphs (`1.`, `2.`, `3.`, ...) are wrapped in sibling `Div` elements or interleaved with inline same-row form option labels and widgets, while leaving numbered sections separated by body prose and two-item sequences quiet.
- PAVE also flags standalone non-table paragraphs (`P`) whose only painted content is an unstroked pure-white filled rectangle over bare white page paper as blank elements (`blank-element/whitespace`), catching blank spacer paragraphs exported with white paragraph background fills while leaving white bars on dark backgrounds, white canvases behind figures or text, stroked white boxes, table cells, and tall layout canvases quiet.
- PAVE warns when column header labels are tagged as side-by-side `P` paragraphs directly above blank `TH` cells in a table's first row (`header-cells/outside-table`), while leaving populated `TH` cells, tables without `TH` headers, single titles above tables, and multi-column headers quiet.
- PAVE locates untagged interior-page bold display chapter banner headings (`heading-text/in-paragraph`) in the upper half of pages without tagged headings when multi-line body prose appears lower on the page, while leaving tagged headings, cover pages, repeated running banners, same-size side-by-side peer blocks, and pages without body prose quiet.
- PAVE warns when consecutive rows in a table column each wrap sequential numbering (`1.`, `2.`, `3.`, ...) in separate single-item `L` lists instead of plain cell paragraphs (`list-tagging/table-split`), while leaving plain numbered cells, genuine multi-item lists inside cells, and two-row sequences quiet.
- PAVE warns when a stacked narrow side box or margin note interrupts a single horizontal line in the reading order (`reading-order/line-interrupted`), while leaving sidebars tagged before or after the line, two-column flows, and scattered diagram nodes quiet.
- PAVE warns when a column of short left-hand row labels (such as `Step 1`..`Step 4`) is tagged after the adjacent column of items to its right (`reading-order/paired-columns`), while leaving correctly ordered row-by-row pairs, right-side labels, unrelated two-column prose, and short two-row pairs quiet.
- PAVE warns when wrapped lines of multi-line table cells are tagged as separate `TR` rows leaving leading columns empty (`table-shape/split-rows`), while leaving indented lowercase sub-items with numeric columns, declared `/RowSpan` cells, and properly wrapped single-cell rows quiet.
- PAVE warns when indented sub-list items are tagged as direct sibling `LI` elements inside a flat outer `L` instead of nested in an inner `L` (`list-tagging/flattened-sublist`), catching aligned indented sub-sequences with a distinct bullet or restart-at-one numbering style while leaving properly nested sub-lists, multi-column lists, same-level lists, and single indented items quiet.
- PAVE warns when a tagged document with no headings and no title-sized tagged text on page 1 hides a title-sized non-watermark line as a top-margin `Artifact` (`artifact-text/header-title`), while leaving documents with tagged headings, larger tagged page-1 titles, repeated body titles, watermarks, and normal running headers quiet.
- PAVE warns when a table cell visually covers two or more rows above empty placeholder cells without declaring `/RowSpan` (`table-shape/missing-row-span`), while leaving declared `/RowSpan` cells, normal unspanned cells above empty cells, and full-table background shapes quiet.
- `heading-start/not-h1` now points directly at the first visible non-`H1` heading when a document opens with an empty whitespace heading before it, while keeping the finding on the leading blank heading if the first visible heading is `H1`.
- PAVE warns when consecutive left-margin line numbers are tagged as real content inside body prose instead of marked as pagination artifacts (`running-header/line-numbers`), while leaving artifacted transcript line numbers, numbered form lines, hanging-indent lists, table row indices, and `Code` blocks quiet.
- PAVE locates larger untagged section headings directly above multi-row tables in headed documents (`heading-text/in-paragraph`), catching chapter, annex, slide, and withdrawal titles that introduce a table without an intervening prose paragraph while keeping side-by-side out-of-table column headers, single-row decorative boxes, numbered table captions, same-size bold labels, and repeated headers quiet.
- PAVE locates untagged section headings inside multi-item lists (`heading-text/in-list`) when a bold (or regular-numbered, bold-titled) hierarchical section item (such as `7.4 Post Tagmentation Cleanup`) wraps a nested sub-list of steps or items, while leaving non-bold list items, plain procedural lists, single-level numbered lists, measurements, and zero-led decimals quiet.
- PAVE warns when words are broken into six or more consecutive single letters separated by spaces or line breaks (`spaced-text/letters`), catching upright vertical margin banners and letter-spaced headings read letter-by-letter by screen readers while leaving 90-degree rotated text, alphabetical and weekday bars, short initials, `Code`, `Artifact`, and `/ActualText` replacements quiet.
- PAVE also detects three or more aligned non-numeric text columns tagged across rows (`reading-order/across-columns`), catching multi-column directories, menus, and checklists while keeping short question/answer rows, numeric tables, and overlapping two-column findings quiet.
- PAVE warns when a list is nested directly inside another `L` element without a preceding parent `LI` item (`list-tagging/nested-list`), catching redundant wrapper `L/L/LI` chains and leading orphan sub-lists (`L/[L, LI]`) while leaving canonical `LI/LBody/L` nesting and ISO/TS 32005 Use Case 1 (`L/[LI, L, LI]`) lists quiet.
- PAVE warns when a single non-list element (such as a `P` or `Part`) packs two or more aligned bulleted lines instead of using `L` and `LI` list tags (`list-tagging/in-paragraph`), while leaving inline bullet separators, single bullet notes, decorative bullet dividers, `Code` blocks, and tagged lists quiet.
- PAVE warns when purely decorative lines of repeated underscores, dashes, or box-drawing characters (`decorative-text/rule`), inline underscore fill-in blanks (`decorative-text/fill-in`), or single-line dot leaders (`decorative-text/leaders`) are tagged as real text without `/ActualText` or `/Alt`, while leaving `Code`, `Artifact`, short rules, equals banners, and normal ellipses quiet.
- PAVE recognizes repeated hollow-circle `'o'` list bullets in `Lbl` elements when checking `ListNumbering` mismatches (`list-numbering/other-bullet`), catching unordered hollow-circle sub-lists mislabelled as ordered (such as `LowerAlpha`) or as another bullet shape while leaving single `'o'` items, alphabetical `o`/`p` sequences, `Circle`/`Unordered` lists, and punctuated `'o.'` labels quiet.
- PAVE reports list labels left inside `LBody` (`list-label/in-body`) for single-item lists that declare an explicit `ListNumbering` style (`Decimal`, `UpperRoman`, `LowerRoman`, `UpperAlpha`, `LowerAlpha`, `Disc`, `Circle`, or `Square`) matching the untagged prefix while keeping unattributed single-item lists, years, measurements, and mismatched prefixes quiet.
- PAVE warns when a single `Note` (or `FENote`) element groups multiple consecutive numbered footnotes or endnotes (`note-text/several`), reporting each page spanned by the combined notes while leaving single notes, multi-paragraph notes, notes with explicit `Lbl` elements, and numbered sub-lists inside a single note quiet.
- PAVE warns when items in a single-column list are tagged out of visual top-to-bottom reading order (`reading-order/list-items`), pointing directly to the first item read after a preceding item (or nested sub-list) that lies below it in the same column while leaving multi-column, horizontal, multi-page, and column-wrapping lists alone.
- PAVE locates more untagged headings (`heading-text/in-paragraph` and `heading-text/in-list`): recognises headings followed by a short parenthetical badge on the same line (such as `Guidance` beside `(New guidance)`) and side-by-side column headings tagged before their column bodies (such as `Guiding principles` and `Outputs`), while keeping key-value rows, running page headers, two-column tables, and corner badges quiet.
- PAVE checks `/ActualText` replacement text against declared `/Lang` values in both `language-words/other` and `language-script/other`, reading the replacement text once per element or marked-content span instead of skipping it while still ignoring the replaced glyphs underneath.
- PAVE also checks split sentences (`paragraph-text/split`) and merged paragraphs (`paragraph-text/several`) inside table data cells (`TD`), isolated per cell so multi-paragraph callout boxes and glossary definitions are caught without affecting header cells (`TH`) or cross-row content.
- PAVE warns when cells in a table row are tagged out of visual left-to-right reading order (`reading-order/table-cells`), pointing directly to the first cell in each affected row read after a cell to its right (including on rotated pages) while leaving pure right-to-left, two-column, wrapped, and nested tables alone.
- PAVE reports more split headings (`heading-text/split`): inline section numbering prefixes (such as `C.` or `1.2`) left in a preceding paragraph beside a heading, same-level headings touching horizontally on a banner line or wrapped in single-child `Div` elements, multi-line headings using `Span` children, and large headings whose first line sits immediately above in another non-heading element with the same font and size.
- PAVE reports more tagged running headers and page numbers: detects repeated top- or bottom-margin headers with an explicit advancing page keyword (such as `Page N` or `Página N`) even when their position shifts slightly across pages (`running-header/tagged`), and flags explicit pagination labels (such as `Page 1 of 1`) or isolated bottom-margin bare page numbers in short documents (`running-header/page-number`).
- PAVE locates more untagged headings (`heading-text/in-paragraph` and `heading-text/in-text`): infers the document's usual body text style across all non-artifact text when most content sits inside layout tables, and splits inline section headings separated by a vertical gap or a right-aligned banner inside single-element containers.
- PAVE reports more placeholder form field names (`field-name-quality/placeholder`): additional default control-type names (such as `DropDownList1`, `RadioButtonList`, and localized defaults like `LijstKeuzerondje`) and bare numeric `/TU` values on text or choice fields (excluding buttons and four-digit years).
- PAVE reports more list labels left inside `LBody` (`list-label/in-body`): image bullets carrying `/ActualText`, lists with blank `Lbl` placeholders, Word hollow-circle `'o'` bullets, Wingdings bullets, hierarchical dotted numbering (such as `8.1`, `8.2` or `8.0`, `9.0`), and lists with empty or bullet-only trailing placeholder items.
- PAVE reports `/ActualText` entries that use private-use code points (`actual-text/private-use`) or `U+FFFD` (`actual-text/replacement`) instead of standard Unicode text, and warns when private-use symbol bullets appear directly inside unlabelled `LBody` elements or mid-sentence (`unicode-mapping/private-use`).
- PAVE locates more single-item lists used as untagged headings (`heading-text/in-list`): in documents that already contain tagged headings, directly above tables, and when export tools leave trailing empty sibling list items.
- PAVE warns when tagged form fields are read before their labels (`reading-order/fields-before-labels`) or when a column of form fields is read from the bottom to the top (`reading-order/fields-upwards`), pointing directly to the first affected `Form` element.
- PAVE warns when a bookmark points to a missing destination, a document title still looks like a template entry, or a sidebar interrupts later paragraphs in the reading order.
- PAVE distinguishes repeated slide backgrounds from scans and short answer blanks from columns of prose.
- PAVE warns about internal links that point to a missing page or have no destination. This also works in PDFs without tags.
- PAVE points out text in a Link tag that falls outside its clickable area. Check for an extra sentence in the tag or a line of the link that readers cannot click.

## 0.5.0

### Start checking with the PDFs that you have

Until now, `--check` failed as long as anything in a file was wrong, so a project with older documents could not use it to notice new problems. Now you can save what is wrong today, and the check only fails for what is new:

```sh
pave docs --check pdfua --check wcag --write-baseline pave-baseline.json
pave docs --check pdfua --check wcag --baseline pave-baseline.json
```

A file without anything new gets the result `known`. That is not `passed`: the file still does not meet the standard. The GitHub Action has the input `baseline` and the output `known`. [The guide](https://github.com/nullptrerror/pave-core/blob/main/crates/pave-cli/README.md#starting-with-files-that-are-not-right-yet) says what a baseline can and cannot notice. Checks without a baseline work as before.

### Check a whole folder

`pave docs --check pdfua` checks all PDFs in a folder and below, and the GitHub Action takes folders too. This works the same in every shell. PowerShell and cmd do not fill in patterns such as `docs/*.pdf`, so the example in the guide failed there, and Windows does not start a program with some hundred long names.

### More to look at

These four warnings ask a person to look. They leave the results for PDF/UA and WCAG unchanged.

- **A notice read as just a title.** The new `artifact-text/only-sentence` warning highlights a sentence marked as decoration just below the title of a one-page notice. If the sentence gives readers an instruction or other information, tag it as a paragraph. Leave decorative text as an artifact.

- **Headers and footers without a label.** The new `pagination-subtype/missing` warning highlights repeated text or advancing page numbers already marked as pagination artifacts in PDF/UA-1. If the text is a running header or footer, keep it as an artifact and add the appropriate subtype. The report shows the page, margin and text to review.

- **A background announced as a graphic.** The new `figure-background/paragraph` warning highlights a solid rectangle tagged as a Figure behind a paragraph. If it is decoration, mark only the rectangle as an artifact. Keep the paragraph tagged. If the colour conveys meaning, keep the Figure and explain that meaning in words.

- **A word tagged as a figure.** The new `drawn-text/inline-figure` warning highlights a row of outlines next to paragraph text when each shape appears to represent a character in the alternative text. Check whether the drawing is a word in the sentence. Keep meaningful icons as figures.

### The same report on every system

Each change of PAVE now has to give the same reports, byte for byte, on Windows, macOS and Linux, and on ARM. Before, only Linux on x86-64 and WebAssembly were compared.

## 0.4.1

### Find paragraphs skipped during list navigation

A numbered item can look correct even when its second paragraph sits outside the list in the PDF tags. A reader jumping from item to item can miss that paragraph.

PAVE now highlights the paragraph when the numbering continues on the same page and the text lines up with both neighboring items. The `list-tagging/continuation` warning shows the item numbers to check. If the paragraph belongs to the preceding item, put both paragraphs in that item's `LBody` and keep the items in one list. Leave independent prose outside the list.

This is advice for review. It does not change PDF/UA or WCAG results.

### Faster checks on short multipage documents

PAVE does less repeated work when collecting text and starts fewer workers for page checks. The [measurements](https://github.com/nullptrerror/pave-core/pull/277) showed the clearest improvement on short multipage documents.

Overall speed was about the same. In [five runs per release](https://github.com/nullptrerror/pave-core/actions/runs/52253846556), one process with four processors wrote full reports for the same 501 public PDFs. The median time was 6.01 seconds in 0.4.1 (5.97 to 6.03) and 6.03 seconds in 0.4.0 (6.02 to 6.06). Median peak memory was 270 MB and 272 MB respectively.

We compared 1,591 full reports before and after the optimization. All findings and locations matched. The report format and command-line options are unchanged.

## 0.4.0

PAVE can now stream one JSON report or error per PDF to standard output without creating report files. This release also finds more navigation problems and makes it easier to tell which findings need human review.

### Scan a list of files

Pass one UTF-8 path per line to `--batch --jsonl`. Each response appears on its own line, in order. Add `--counts` to keep all checks, rule groups and page totals in a smaller report. Leave it off when you need individual locations and examples.

```sh
printf '%s\n' guide.pdf 'annual report.pdf' | pave --batch --jsonl --counts
```

- Check each response. `ok: true` means a report was produced. Check `report.scan.engineCompleted` and `report.results` for incomplete checks and failures.
- A bad row returns an error and the next file still runs. A broken input or output stream exits with code 1. A batch can exit with code 0 even if individual files failed.
- Existing single-file commands still work. PAVE refuses to write a report over the current input PDF, including through a hard link. Use a different destination for each report.
- Rust callers can return `false` from `ScanHooks::wants_locations` to skip collecting locations and previews.

### What to review after upgrading

- **Navigation.** Review text that looks like a heading, list or table of contents but is tagged as ordinary paragraphs. The new table warning looks for at least three rows and two numeric columns. PAVE also flags reading order that jumps between columns.
- **Text and media.** New warnings cover empty replacement text, unexpected character mappings, language mismatches and audio or video that needs manual review.
- **PDF/UA.** Checks now cover fonts in forms and annotations, form structure, malformed language tags and version mismatches. Some documents can now fail PDF/UA with no change to their WCAG results.
- **Contrast.** Reports group findings by line. If PAVE cannot determine contrast for text drawn on a large glyph, it marks the check incomplete. Review that area visually.
- **Fewer false alarms.** PAVE handles transparent images, text hidden by other content, repeated table headers and pages with shifted coordinates more accurately.

### How much time can batch mode save?

With 562 small PDFs from the [test suite](https://github.com/nullptrerror/pave-core/tree/v0.4.0/fixtures/pdfs), counts-only reports took a median **0.554 seconds** in one streaming process versus **6.822 seconds** starting one process per file. All 2,248 report pairs matched except for elapsed time.

Four alternating runs per mode on Windows 11 with a Ryzen 9 3900X took 0.532–0.560 seconds streaming and 6.762–11.258 seconds separately. The first separate run was unusually slow. The files totaled 5.10 MB. The measurement includes process startup, scanning and reading stdout. Larger documents spend more time in the scanner, so the benefit varies.

With one process per version and full reports, **0.4.0 took 7.6% longer than 0.3.1** on 501 shared PDFs. Median time rose from 5.96 to 6.41 seconds, while median peak memory fell from 273 to 254 MB. Both versions read all 502 files. The [comparison](https://github.com/nullptrerror/pave-core/actions/runs/52215438884) used five runs on Linux and left out one file for every program because veraPDF returned no result for it. The small-file test above measures the benefit of reusing a process.

### Guides

[Command line](https://github.com/nullptrerror/pave-core/blob/v0.4.0/crates/pave-cli/README.md) · [JSON report fields](https://github.com/nullptrerror/pave-core/blob/v0.4.0/docs/report.md) · [Findings and fixes](https://github.com/nullptrerror/pave-core/blob/v0.4.0/docs/findings.md) · [Coverage](https://github.com/nullptrerror/pave-core/blob/v0.4.0/docs/coverage.md) · [Accuracy](https://github.com/nullptrerror/pave-core/blob/v0.4.0/docs/accuracy.md) · [AI assistants](https://github.com/nullptrerror/pave-core/blob/v0.4.0/docs/assistants.md) · [Detailed changes](https://github.com/nullptrerror/pave-core/blob/8dd4e582538da5988e2f3afbaf2ec31598471959/CHANGELOG.md#unreleased)

## 0.3.1

### What is new

- An image for Docker, `ghcr.io/nullptrerror/pave`, for x86-64 and ARM.

### What is better

- The programs for Windows start without the Microsoft Visual C++ runtime, which a new Windows does not have.

The checks and their results are the same as in 0.3.0.

[All changes since 0.3.0](https://github.com/nullptrerror/pave-core/compare/v0.3.0...v0.3.1)

## 0.3.0

### What is new

- **The program for Linux runs on older systems.** The one of 0.2.1 needs glibc 2.38, so it does not start on Ubuntu 22.04, Debian 12 or Red Hat Enterprise Linux 9. Now it needs 2.28, from 2018.
- Programs for Linux and Windows on ARM, and static ones for Alpine and other systems without glibc.
- Installation with Homebrew, Scoop and `cargo binstall`, and an action for GitHub workflows. The [guide](https://github.com/nullptrerror/pave-core/blob/main/crates/pave-cli/README.md) has the commands.

### What is better

- Text that is not tagged or has no language, and body text that is marked as an artifact, is listed once for each line instead of once for each piece that the file paints. A word can have a piece for each letter. The finding also quotes the text. Reports of untagged files are often less than half as large, and some of these files are scanned in two thirds of the time.
- Form fields outside the structure tree are named.
- crates.io and docs.rs have a guide for each crate, and the links on crates.io work. The npm package contains this changelog.

### For developers

- The npm package, the Rust crate and the command line are used as before.
- **Reports have fewer places for texts without a tag or a language,** because each line is one place. If you compare the number of places between versions, expect smaller ones. The findings and the results of a file are the same.

[All changes since 0.2.1](https://github.com/nullptrerror/pave-core/compare/v0.2.1...v0.3.0)

## 0.2.1

> **Please upgrade if you scan files from other people.** A file of a few hundred bytes can make 0.2.0 use up all memory.

### What is new

- A warning for texts of a paragraph that are read in the wrong order (`reading-order/in-paragraph`).
- A quality warning for sentences that go on in the next paragraph element, such as at the end of a page (`paragraph-text/split`).
- A finding for fonts that give readers the wrong letters (`unicode-mapping/other-letters`): ligatures that lose some, so that "Office" is read as "Oice", and Greek letters that become Latin ones.

### What is better

- **A file of a few hundred bytes can no longer use up all memory.** It had structure elements without an object number in a list that contains itself.
- Lists that many structure elements or pages share are read a limited number of times.
- A small file can no longer keep a scan busy for minutes. All pages together have a limit for the work that their content takes, and those after it are listed as `page-content/not-checked`. The busiest of about 12,000 files needs less than half of it.
- The colours behind the texts also have a limit for all pages together. A file of 9 KB could take several GB of memory for them.
- A file with very many links to long addresses no longer takes gigabytes of memory.
- Content inside many marks, or in marks with long texts, is read much faster and in little memory. Such a page could take several GB, or was listed as `page-content/not-checked`.
- Large compressed streams are decompressed several times faster.
- A faint border of a form field is now also found if a picture or a colour at another field of the page cannot be read. A field whose own border or background cannot be read is listed as `field-outline/not-checked`.

### For developers

- The npm package and `Scanner` are used as before.
- **In Rust,** some types that `ScanHooks` hands out have changed. `Leaf::marks` is a `MarkList`, `Leaf::clip_shapes` is a function, and the records and sequences of a page have the number of their marks, which `PageContent::marks_of` looks up. `content_model::parse_marks` is gone, and `structure_model::kids` returns a slice.
- Both crates come with the text of the licence.

[All changes since 0.2.0](https://github.com/nullptrerror/pave-core/compare/v0.2.0...v0.2.1)

## 0.2.0

`pave` checks more, explains better what it finds, and copes with damaged and hostile files.

> **Please upgrade if you scan files from other people.** Some very small files can make 0.1.1 hang or crash.

### What is new

**More is checked**

- Files that declare PDF/UA-2 are checked against PDF/UA-2. All others are still checked against PDF/UA-1.
- WCAG has new rules: links that only their colour tells from the text, faint outlines of form fields, fields that open something on their own when they are reached or filled in, time limits, and pages that are read from the bottom to the top.
- Lists, tables, headings, languages, fonts, annotations and links are checked more closely. There are also hints for things that a person should look at, such as an alternative text that is only a placeholder.
- The contrast of text is measured as the page shows it, with its colour spaces, transparency, pictures and gradients. Text in form fields is included.

**Findings that are easier to act on**

- Each finding names the clause of the standard behind it, and the text, font, link or structure element that it is about.
- What could not be checked is now called `not-checked`. It is no longer counted as a mistake of the document.
- The WCAG result lists which success criteria were checked in part, and which ones still need a person.

**Command line**

- `pave file.pdf --text` prints a short summary for people.
- `pave docs/*.pdf --check pdfua` checks many files at once. The exit code says if one of them fails.

**Damaged and very large files**

- Files with mistakes in their structure are read as far as possible, and the report says what is missing.
- Time and memory have limits, which [docs/limits.md](https://github.com/nullptrerror/pave-core/blob/v0.2.0/docs/limits.md) lists.
- Large files are scanned faster. In our [benchmark](https://github.com/nullptrerror/pave-core/blob/v0.2.0/docs/benchmark.md), a file with 5,364 pages takes 4 seconds instead of 8 in WebAssembly, and 1.4 seconds instead of 2.7 on the command line. Small files need about 20 MB more memory than before.

**For developers**

- The npm package has complete TypeScript declarations, and its README shows how to scan in a Web Worker.
- The npm package and the programs come with the licences of all libraries in them.
- [docs/accuracy.md](https://github.com/nullptrerror/pave-core/blob/v0.2.0/docs/accuracy.md) compares the results with two public sets of test files. In the veraPDF corpus, 239 of 240 wrong files are noticed.

### Upgrading from 0.1

- **A file can get another result than before**, because there are more rules and fewer false alarms.
- **The identifiers and texts of all findings are new.** An `id` is now `<rule>/<finding>`, such as `heading-levels/skipped`. Please match on it and not on the text.
- **Reports have the format 2.1.** The new status `not-checked` can be in every result and finding. New fields are `references`, `element`, `pdfuaPart`, and for WCAG `version`, `level` and `coverage`.
- **A picture has its preview only at the first place** where a finding lists it.
- **In Rust,** `ScanHooks` has fewer methods. `WalkerPolicy`, `RulePolicy` and the hooks that no scan needed are gone.

[All changes since 0.1.1](https://github.com/nullptrerror/pave-core/compare/v0.1.1...v0.2.0)

## 0.1.1

The first public version.
