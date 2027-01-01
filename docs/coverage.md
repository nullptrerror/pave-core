# What PAVE looks for, and what not yet

<!-- Written by scripts/coverage.mjs. Change docs/coverage.json instead. -->

This page goes through the two lists that tell how a PDF can fail, and says which findings PAVE has for each entry:

- The [Matterhorn Protocol 1.1](https://pdfa.org/resource/the-matterhorn-protocol/) of the PDF Association has all the ways in which a file can break PDF/UA-1. For each one, it says whether a program can decide it, or only a person. The texts here are our own short form.
- [WCAG 2.2](https://www.w3.org/TR/WCAG22/) has the success criteria of the levels A and AA.

An entry only counts if one of the [example files](../fixtures) shows it: the file has the mistake, and the report has the finding. The tests compare these reports with every change.

|  | Entries | Fail the file | Only ask a person to look | Nothing yet |
| --- | --- | --- | --- | --- |
| PDF/UA-1, what a program can decide | 87 | 85 | 1 | 1 |
| PDF/UA-1, what only a person can decide | 48 | 4 | 28 | 16 |
| WCAG 2.2, A and AA | 55 | 13 | 12 | 30 |

An entry with a finding is not solved. Most criteria of WCAG are about much more than one finding can notice, and what only a person can decide stays open even if PAVE has nothing to say. [Accuracy](accuracy.md) has how often the findings are right.

## Progress

How many entries had a finding after each change. All rows use the list of today and the findings that stand for its entries today, so an entry counts from the day on which an example file first showed one of them.

| Date | A program, of 87 | A person, of 48 | WCAG, of 55 | New |
| --- | --- | --- | --- | --- |
| 2026-12-28 | 86 | 32 | 25 | 18-002 |
| 2026-12-28 | 86 | 31 | 25 | 13-008 |
| 2026-12-26 | 86 | 30 | 25 | 15-004 |
| 2026-12-26 | 86 | 29 | 25 | 02-002, 13-003 |
| 2026-12-26 | 86 | 27 | 25 | 03-002, 03-003, 05-001, 05-002, 05-003, 22-001, 29-001, 1.2.1, 1.2.2, 1.2.3, 1.2.5, 1.4.2, 2.2.2, 2.3.1 |
| 2026-12-26 | 86 | 20 | 18 | 17-003, 28-006, 28-016, 31-018 |
| 2026-12-26 | 82 | 20 | 18 | 24-001 |
| 2026-12-23 | 82 | 19 | 18 | 09-001, 1.3.2 |
| 2026-12-23 | 82 | 18 | 17 | 1.4.11 |
| 2026-12-23 | 82 | 18 | 16 | 15-005, 18-001, 28-013 |
| 2026-12-23 | 82 | 15 | 16 | 1.4.1 |
| 2026-12-23 | 82 | 15 | 15 | 28-018 |
| 2026-12-23 | 81 | 15 | 15 | 2.2.1, 3.2.1, 3.2.2 |
| 2026-12-23 | 81 | 15 | 12 | 11-007 |
| 2026-12-23 | 81 | 14 | 12 | 08-001, 13-001, 1.4.5 |
| 2026-12-23 | 81 | 12 | 11 | 30-002 |
| 2026-12-22 | 80 | 12 | 11 | 16-001, 16-002, 16-003 |
| 2026-12-22 | 80 | 9 | 11 | 31-011, 31-012, 31-013, 31-014, 31-015, 31-016, 31-017, 31-023, 31-025, 31-026, 31-030 |
| 2026-12-22 | 69 | 9 | 11 | 31-028, 31-029 |
| 2026-12-22 | 67 | 9 | 11 | 28-014, 28-015 |
| 2026-12-22 | 65 | 9 | 11 | 28-012 |
| 2026-12-22 | 64 | 9 | 11 | 11-006 |
| 2026-12-22 | 63 | 9 | 11 | the first 83 |

## Nothing yet

For many of these, a program can still notice a typical case and ask a person to look. If you have an idea for one, or a PDF that shows it, [contributing](../CONTRIBUTING.md) says how to send it. "Help wanted" leads to a description of how it could be done.

### What a program can decide

| Matterhorn | What is wrong with the file |
| --- | --- |
| 26-001 | The file is encrypted and does not say what is allowed. The scan stops with an error that names the missing entry. Nobody can decrypt such a file, because the key depends on that entry. |

### What only a person can decide

| Matterhorn | What is wrong with the file |
| --- | --- |
| 03-001 | An action makes something flicker |
| 04-001 | Colour, contrast, format or layout say something that the tags do not |
| 08-002 | Recognised text is not tagged |
| 09-003 | The type of a tag does not fit its content ([help wanted](https://github.com/nullptrerror/pave-core/issues/226)) |
| 12-001 | A character made of several pieces, such as a large bracket, is not tagged as one |
| 13-002 | The text for a link with a picture leaves out the link or the picture |
| 13-005 | A figure has a replacement text, but needs a description |
| 13-006 | Parts of one picture are tagged as several |
| 13-007 | There is a more accessible form of the content, which is not used |
| 14-004 | A heading tag has something else than an Arabic numeral |
| 14-005 | A heading of level 7 or lower does not say so |
| 15-002 | The header cell of a column is not tagged as one |
| 17-001 | A formula is not tagged as one |
| 28-001 | An annotation is at a wrong place in the reading order |
| 28-003 | An annotation is used for its looks, and not tagged as what it is |
| 31-010 | The licence of a font does not allow embedding ([help wanted](https://github.com/nullptrerror/pave-core/issues/241)) |

### Criteria of WCAG

| WCAG | Criterion | Level |
| --- | --- | --- |
| 1.2.4 | Captions (Live) | AA |
| 1.3.3 | Sensory Characteristics | A |
| 1.3.4 | Orientation | AA |
| 1.3.5 | Identify Input Purpose | AA |
| 1.4.4 | Resize Text | AA |
| 1.4.10 | Reflow | AA |
| 1.4.12 | Text Spacing | AA |
| 1.4.13 | Content on Hover or Focus | AA |
| 2.1.1 | Keyboard | A |
| 2.1.2 | No Keyboard Trap | A |
| 2.1.4 | Character Key Shortcuts | A |
| 2.4.1 | Bypass Blocks | A |
| 2.4.7 | Focus Visible | AA |
| 2.4.11 | Focus Not Obscured (Minimum) | AA |
| 2.5.1 | Pointer Gestures | A |
| 2.5.2 | Pointer Cancellation | A |
| 2.5.3 | Label in Name | A |
| 2.5.4 | Motion Actuation | A |
| 2.5.7 | Dragging Movements | AA |
| 2.5.8 | Target Size (Minimum) | AA |
| 3.2.3 | Consistent Navigation | AA |
| 3.2.4 | Consistent Identification | AA |
| 3.2.6 | Consistent Help | A |
| 3.3.1 | Error Identification | A |
| 3.3.2 | Labels or Instructions | A |
| 3.3.3 | Error Suggestion | AA |
| 3.3.4 | Error Prevention (Legal, Financial, Data) | AA |
| 3.3.7 | Redundant Entry | A |
| 3.3.8 | Accessible Authentication (Minimum) | AA |
| 4.1.3 | Status Messages | AA |

## With a finding

<details>
<summary>PDF/UA-1, what a program can decide</summary>

| Matterhorn | What is wrong with the file | Findings |
| --- | --- | --- |
| 01-003 | An artifact is inside tagged content | [`artifact-nesting/inside-tagged`](findings.md#artifact-nesting) |
| 01-004 | Tagged content is inside an artifact | [`tagged-nesting/inside-artifact`](findings.md#tagged-nesting) |
| 01-005 | Content is neither tagged nor an artifact | [`content-tagging/untagged-image`](findings.md#content-tagging), [`content-tagging/untagged-path`](findings.md#content-tagging), [`content-tagging/untagged-shading`](findings.md#content-tagging), [`content-tagging/untagged-text`](findings.md#content-tagging) |
| 01-007 | The file says that its tags may be wrong | [`tag-suspects/present`](findings.md#tag-suspects) |
| 02-001 | A custom type leads to no standard type | [`role-map-custom/unmapped`](findings.md#role-map-custom) |
| 02-003 | Mappings go in a circle | [`role-map-cycle/circular`](findings.md#role-map-cycle) |
| 02-004 | A standard type is mapped to another one | [`role-map-standard/remapped`](findings.md#role-map-standard) |
| 06-001 | The document has no XMP metadata | [`xmp-metadata/missing`](findings.md#xmp-metadata) |
| 06-002 | The metadata do not say that the file is PDF/UA | [`pdfua-identifier/missing`](findings.md#pdfua-identifier), [`pdfua-identifier/other-part`](findings.md#pdfua-identifier), [`pdfua-identifier/wrong-prefix`](findings.md#pdfua-identifier) |
| 06-003 | The metadata have no title | [`document-title/missing`](findings.md#document-title) |
| 07-001 | The file does not ask for the title to be shown | [`title-display/off`](findings.md#title-display) |
| 07-002 | The file asks for its name to be shown instead of the title | [`title-display/off`](findings.md#title-display) |
| 09-004 | A part of a table is at a wrong place | [`nesting`](findings.md#nesting) |
| 09-005 | A part of a list is at a wrong place | [`list-body/not-one`](findings.md#list-body), [`nesting`](findings.md#nesting) |
| 09-006 | A part of a table of contents is at a wrong place | [`nesting`](findings.md#nesting) |
| 09-007 | A part of a Ruby element is at a wrong place | [`nesting`](findings.md#nesting) |
| 09-008 | A part of a Warichu element is at a wrong place | [`nesting`](findings.md#nesting) |
| 10-001 | A character has no Unicode value | [`unicode-mapping/unmapped`](findings.md#unicode-mapping) |
| 11-001 | Text has no language | [`text-language/undetermined`](findings.md#text-language) |
| 11-002 | An alternative or replacement text or an expansion has no language | [`actual-text-language/undetermined`](findings.md#actual-text-language), [`alt-language/undetermined`](findings.md#alt-language), [`expansion-language/undetermined`](findings.md#expansion-language) |
| 11-003 | A bookmark has no language | [`bookmark-language/undetermined`](findings.md#bookmark-language) |
| 11-004 | The description of an annotation has no language | [`annotation-language/undetermined`](findings.md#annotation-language) |
| 11-005 | The name of a form field has no language | [`field-name-language/undetermined`](findings.md#field-name-language) |
| 11-006 | The metadata have no language | [`metadata-language/undetermined`](findings.md#metadata-language) |
| 13-004 | A figure has no alternative or replacement text | [`figure-alt/blank-replacement`](findings.md#figure-alt), [`figure-alt/missing`](findings.md#figure-alt) |
| 14-002 | The first heading is not H1 | [`heading-start/empty`](findings.md#heading-start) (warning), [`heading-start/not-h1`](findings.md#heading-start) |
| 14-003 | A heading level is skipped | [`heading-levels/skipped`](findings.md#heading-levels) |
| 14-006 | One part has more than one H | [`heading-per-section/repeated`](findings.md#heading-per-section) |
| 14-007 | The document has both H and numbered headings | [`heading-style/mixed`](findings.md#heading-style) |
| 15-003 | A header cell does not say whether it is for a row or a column | [`header-cells/group-row`](findings.md#header-cells) (warning), [`header-cells/no-scope`](findings.md#header-cells), [`header-cells/outside-table`](findings.md#header-cells) (warning), [`header-cells/row-column`](findings.md#header-cells) (warning), [`header-cells/unassociated`](findings.md#header-cells), [`header-cells/unknown`](findings.md#header-cells) |
| 17-002 | A formula has no alternative text | [`formula-alt/blank-replacement`](findings.md#formula-alt), [`formula-alt/missing`](findings.md#formula-alt) |
| 17-003 | A character of a formula has no Unicode value | [`unicode-mapping/unmapped`](findings.md#unicode-mapping) |
| 19-003 | A note has no identifier | [`note-id/missing`](findings.md#note-id) |
| 19-004 | Two notes have the same identifier | [`note-id-unique/duplicate`](findings.md#note-id-unique) |
| 20-001 | Another set of layers has no name | [`layer-name/missing`](findings.md#layer-name) |
| 20-002 | The default set of layers has no name | [`layer-name/missing`](findings.md#layer-name) |
| 20-003 | Layers change by themselves | [`layer-auto-state/present`](findings.md#layer-auto-state) |
| 21-001 | An attached file does not have both of its names | [`embedded-file-name/blank`](findings.md#embedded-file-name), [`embedded-file-name/missing`](findings.md#embedded-file-name) |
| 25-001 | The form is made by XFA while it is open | [`xfa-form/dynamic`](findings.md#xfa-form) |
| 26-002 | The security settings keep assistive technology out | [`encryption-access/blocked`](findings.md#encryption-access) |
| 28-002 | An annotation is not in an Annot element | [`annotation-tagging/untagged`](findings.md#annotation-tagging), [`annotation-tagging/wrong-element`](findings.md#annotation-tagging) |
| 28-004 | An annotation has no description | [`annotation-alt/blank`](findings.md#annotation-alt), [`annotation-alt/missing`](findings.md#annotation-alt) |
| 28-005 | A form field has no name for readers | [`field-name/missing`](findings.md#field-name) |
| 28-006 | An annotation of an unknown type breaks the rules for annotations | [`annotation-alt/missing`](findings.md#annotation-alt) |
| 28-007 | The file has a trap network | [`trap-network/present`](findings.md#trap-network) |
| 28-008 | A page with annotations does not say in which order the Tab key goes | [`tab-order/not-structure`](findings.md#tab-order) |
| 28-009 | The Tab key goes in another order than that of the tags | [`tab-order/not-structure`](findings.md#tab-order) |
| 28-010 | A form field is not in a Form element | [`widget-tagging/untagged`](findings.md#widget-tagging), [`widget-tagging/wrong-element`](findings.md#widget-tagging) |
| 28-011 | A link is not in a Link element | [`link-tagging/untagged`](findings.md#link-tagging), [`link-tagging/wrong-element`](findings.md#link-tagging) |
| 28-012 | A link has no description | [`link-description/blank`](findings.md#link-description), [`link-description/missing`](findings.md#link-description) |
| 28-014 | A film or sound does not say what type of data it is | [`media-clip-type/missing`](findings.md#media-clip-type) |
| 28-015 | A film or sound has no alternative text | [`media-clip-alt/blank`](findings.md#media-clip-alt), [`media-clip-alt/missing`](findings.md#media-clip-alt) |
| 28-016 | The file of an attachment on the page does not have both of its names | [`embedded-file-name/missing`](findings.md#embedded-file-name) |
| 28-017 | A printer's mark is tagged | [`printer-mark/tagged`](findings.md#printer-mark) |
| 28-018 | What a printer's mark paints is no artifact | [`printer-mark/content`](findings.md#printer-mark) |
| 30-001 | The page takes content from another file | [`reference-xobject/present`](findings.md#reference-xobject) |
| 30-002 | Tagged content is painted more than once from one form | [`reused-form/tagged-content`](findings.md#reused-form) |
| 31-001 | A font and its CMap are for characters of different registries | [`cid-registry/mismatch`](findings.md#cid-registry) |
| 31-002 | A font and its CMap are for different sets of characters | [`cid-ordering/mismatch`](findings.md#cid-ordering) |
| 31-003 | A font is for an older version of the characters than its CMap | [`cid-supplement/too-low`](findings.md#cid-supplement) |
| 31-004 | The entry that leads from characters to glyphs is wrong | [`cid-to-gid-map/invalid`](findings.md#cid-to-gid-map) |
| 31-005 | The entry that leads from characters to glyphs is missing | [`cid-to-gid-map/invalid`](findings.md#cid-to-gid-map) |
| 31-006 | A CMap that is not one of the standard ones is not embedded | [`cmap-embedding/not-embedded`](findings.md#cmap-embedding) |
| 31-007 | A CMap and its data have different writing directions | [`cmap-writing-mode/mismatch`](findings.md#cmap-writing-mode) |
| 31-008 | A CMap uses one that is not one of the standard ones | [`cmap-parent/not-predefined`](findings.md#cmap-parent) |
| 31-009 | A font is not embedded | [`font-embedding/not-embedded`](findings.md#font-embedding) |
| 31-011 | A glyph is missing in an embedded font | [`font-glyphs/missing`](findings.md#font-glyphs) |
| 31-012 | The list of glyphs of a Type 1 font leaves some out | [`font-subset/charset-incomplete`](findings.md#font-subset) |
| 31-013 | The list of glyphs of a Type 1 font has some that the font does not have | [`font-subset/charset-extra`](findings.md#font-subset) |
| 31-014 | The list of glyphs of a CID font leaves some out | [`font-subset/cidset-incomplete`](findings.md#font-subset) |
| 31-015 | The list of glyphs of a CID font has some that the font does not have | [`font-subset/cidset-extra`](findings.md#font-subset) (warning) |
| 31-016 | The widths in the file and in the font are different | [`font-widths/mismatch`](findings.md#font-widths) |
| 31-017 | A TrueType font for letters has no character map for them | [`truetype-cmap/none`](findings.md#truetype-cmap) |
| 31-018 | A letter is not in the character map of a TrueType font | [`font-glyphs/missing`](findings.md#font-glyphs) |
| 31-019 | A TrueType font for letters has no encoding | [`truetype-encoding/unsupported`](findings.md#truetype-encoding) |
| 31-020 | The encoding of a TrueType font for letters names no base | [`truetype-encoding/unsupported`](findings.md#truetype-encoding) |
| 31-021 | The encoding of a TrueType font for letters is not one of the two allowed ones | [`truetype-encoding/unsupported`](findings.md#truetype-encoding) |
| 31-022 | A changed encoding has names that are not in the Adobe Glyph List | [`truetype-glyph-names/unlisted`](findings.md#truetype-glyph-names) |
| 31-023 | A changed encoding needs a Unicode character map, which the font does not have | [`truetype-cmap/no-unicode`](findings.md#truetype-cmap) |
| 31-024 | A TrueType font for symbols has an encoding | [`symbolic-truetype/has-encoding`](findings.md#symbolic-truetype) |
| 31-025 | A TrueType font for symbols has no character map | [`truetype-cmap/none`](findings.md#truetype-cmap) |
| 31-026 | A TrueType font for symbols has several character maps, and none for symbols | [`truetype-cmap/ambiguous`](findings.md#truetype-cmap) |
| 31-027 | A font does not say which characters it has, and its names or encoding do not either | [`unicode-mapping/dingbats`](findings.md#unicode-mapping), [`unicode-mapping/unmapped`](findings.md#unicode-mapping) |
| 31-028 | A character has the Unicode value 0 | [`unicode-mapping/invalid`](findings.md#unicode-mapping) |
| 31-029 | A character has a Unicode value that stands for none (U+FEFF or U+FFFE) | [`unicode-mapping/invalid`](findings.md#unicode-mapping) |
| 31-030 | Text uses the glyph for unknown characters | [`font-glyphs/notdef`](findings.md#font-glyphs) |

</details>

<details>
<summary>PDF/UA-1, what only a person can decide</summary>

| Matterhorn | What is wrong with the file | Findings |
| --- | --- | --- |
| 01-001 | Something that is no content, such as a decoration, is tagged | [`off-page-content/tagged`](findings.md#off-page-content) (warning), [`tagged-drawing/no-figure`](findings.md#tagged-drawing) (warning) |
| 01-002 | Content is marked as an artifact | [`artifact-text/header-title`](findings.md#artifact-text) (warning), [`artifact-text/in-body`](findings.md#artifact-text) (warning), [`artifact-text/only-sentence`](findings.md#artifact-text) (warning) |
| 01-006 | A tag or its attributes do not fit the content | [`blank-element/whitespace`](findings.md#blank-element) (warning), [`decorative-text/fill-in`](findings.md#decorative-text) (warning), [`decorative-text/leaders`](findings.md#decorative-text) (warning), [`decorative-text/rule`](findings.md#decorative-text) (warning), [`heading-text/in-list`](findings.md#heading-text) (warning), [`heading-text/in-paragraph`](findings.md#heading-text) (warning), [`heading-text/in-text`](findings.md#heading-text) (warning), [`heading-text/paragraph`](findings.md#heading-text) (warning), [`heading-text/split`](findings.md#heading-text) (warning), [`heading-text/title-level`](findings.md#heading-text) (warning), [`link-area/partial`](findings.md#link-area) (warning), [`list-label/in-body`](findings.md#list-label) (warning), [`paragraph-text/several`](findings.md#paragraph-text) (warning), [`paragraph-text/split`](findings.md#paragraph-text) (warning), [`table-tagging/in-figure`](findings.md#table-tagging) (warning), [`table-tagging/paragraphs`](findings.md#table-tagging) (warning), [`toc-tagging/paragraphs`](findings.md#toc-tagging) (warning) |
| 02-002 | A custom type is mapped to a type with another meaning | [`role-map-meaning/caption`](findings.md#role-map-meaning) (warning), [`role-map-meaning/heading`](findings.md#role-map-meaning) (warning) |
| 03-002 | A film or another medium flickers | [`media/film`](findings.md#media) (warning) |
| 03-003 | A script makes something flicker | [`time-limit/script`](findings.md#time-limit) (warning) |
| 05-001 | The sound of a film has no other form, such as a transcript | [`media/film`](findings.md#media) (warning) |
| 05-002 | A sound has no other form, such as a transcript | [`media/sound`](findings.md#media) (warning) |
| 05-003 | A script beeps, and nothing else says the same | [`media/beep`](findings.md#media) (warning) |
| 06-004 | The title does not say what the document is | [`title-quality/looks-generated`](findings.md#title-quality) (warning), [`title-quality/placeholder`](findings.md#title-quality) (warning) |
| 08-001 | Text recognition made many mistakes | [`scanned-page/hidden-text`](findings.md#scanned-page) (warning), [`scanned-page/no-text`](findings.md#scanned-page) (warning) |
| 09-001 | The tags are in the wrong order | [`reading-order/across-columns`](findings.md#reading-order) (warning), [`reading-order/fields-before-labels`](findings.md#reading-order) (warning), [`reading-order/fields-upwards`](findings.md#reading-order) (warning), [`reading-order/figure-section`](findings.md#reading-order) (warning), [`reading-order/in-paragraph`](findings.md#reading-order) (warning), [`reading-order/labels-before-values`](findings.md#reading-order) (warning), [`reading-order/line-interrupted`](findings.md#reading-order) (warning), [`reading-order/list-items`](findings.md#reading-order) (warning), [`reading-order/paired-columns`](findings.md#reading-order) (warning), [`reading-order/row-blocks`](findings.md#reading-order) (warning), [`reading-order/sidebar`](findings.md#reading-order) (warning), [`reading-order/table-cells`](findings.md#reading-order) (warning), [`reading-order/upwards`](findings.md#reading-order) (warning) |
| 09-002 | A tag is inside one where it makes no sense, such as a table in a heading | [`content-placement/not-allowed`](findings.md#content-placement), [`content-placement/questionable`](findings.md#content-placement) (warning), [`nesting`](findings.md#nesting), [`note-in-paragraph/nested`](findings.md#note-in-paragraph) (warning) |
| 11-007 | The language is not the one of the text | [`language-script/other`](findings.md#language-script) (warning), [`language-words/other`](findings.md#language-words) (warning) |
| 13-001 | A picture or drawing is not tagged as a figure | [`drawn-checkbox/no-alternative`](findings.md#drawn-checkbox) (warning), [`drawn-icon/stacked-glyphs`](findings.md#drawn-icon) (warning), [`drawn-text/no-alternative`](findings.md#drawn-text) (warning), [`tagged-image/no-alternative`](findings.md#tagged-image) (warning) |
| 13-003 | A caption is not tagged as one | [`role-map-meaning/caption`](findings.md#role-map-meaning) (warning) |
| 13-008 | A figure that is read as text has no replacement text | [`drawn-text/inline-figure`](findings.md#drawn-text) (warning) |
| 14-001 | Headings are not tagged | [`headings/none`](findings.md#headings) (warning) |
| 15-001 | The header cell of a row is not tagged as one | [`table-cells/missing`](findings.md#table-cells) (warning) |
| 15-004 | Something without rows and columns is tagged as a table | [`table-cells/one-line`](findings.md#table-cells) (warning) |
| 15-005 | It is not clear which header a cell belongs to | [`header-cells/contradictory-scope`](findings.md#header-cells) (warning) |
| 16-001 | A list with numbers does not say that it has them | [`list-numbering/missing`](findings.md#list-numbering), [`list-numbering/other-bullet`](findings.md#list-numbering) (warning), [`list-numbering/other-style`](findings.md#list-numbering) (warning), [`list-numbering/unnumbered`](findings.md#list-numbering) |
| 16-002 | A list with numbers names a style without numbers | [`list-numbering/missing`](findings.md#list-numbering), [`list-numbering/other-bullet`](findings.md#list-numbering) (warning), [`list-numbering/other-style`](findings.md#list-numbering) (warning), [`list-numbering/unnumbered`](findings.md#list-numbering) |
| 16-003 | A list is not tagged as one | [`list-tagging/continuation`](findings.md#list-tagging) (warning), [`list-tagging/flattened-sublist`](findings.md#list-tagging) (warning), [`list-tagging/in-paragraph`](findings.md#list-tagging) (warning), [`list-tagging/nested-list`](findings.md#list-tagging) (warning), [`list-tagging/paragraphs`](findings.md#list-tagging) (warning), [`list-tagging/split`](findings.md#list-tagging) (warning), [`list-tagging/table-split`](findings.md#list-tagging) (warning) |
| 18-001 | A header or footer is not an artifact | [`running-header/line-numbers`](findings.md#running-header) (warning), [`running-header/page-number`](findings.md#running-header) (warning), [`running-header/tagged`](findings.md#running-header) (warning) |
| 18-002 | The artifact of a header or footer does not say which of the two it is | [`pagination-subtype/missing`](findings.md#pagination-subtype) (warning) |
| 19-001 | A footnote or endnote is not tagged as a note | [`note-label/missing`](findings.md#note-label) (warning) |
| 19-002 | The reference to a note is not tagged as one | [`note-reference/none`](findings.md#note-reference) (warning) |
| 22-001 | A thread of articles leads through the text in the wrong order | [`article-thread/other-order`](findings.md#article-thread) (warning) |
| 24-001 | A form that nobody can fill in on the screen does not say which fields it shows | [`form-element/no-field`](findings.md#form-element) |
| 28-013 | A link depends on where in it somebody clicks, and nothing else does the same | [`link-map/on-server`](findings.md#link-map) (warning) |
| 29-001 | A script needs keys to be pressed at a certain time | [`time-limit/script`](findings.md#time-limit) (warning) |

</details>

<details>
<summary>WCAG 2.2, A and AA</summary>

| WCAG | Criterion | Findings |
| --- | --- | --- |
| 1.1.1 | Non-text Content | [`actual-text/encoding`](findings.md#actual-text) (warning), [`actual-text/private-use`](findings.md#actual-text) (warning), [`actual-text/replacement`](findings.md#actual-text), [`alt-quality/looks-generated`](findings.md#alt-quality) (warning), [`alt-quality/placeholder`](findings.md#alt-quality) (warning), [`annotation-alt/blank`](findings.md#annotation-alt), [`annotation-alt/missing`](findings.md#annotation-alt), [`decorative-text/fill-in`](findings.md#decorative-text) (warning), [`decorative-text/leaders`](findings.md#decorative-text) (warning), [`decorative-text/rule`](findings.md#decorative-text) (warning), [`drawn-checkbox/no-alternative`](findings.md#drawn-checkbox) (warning), [`drawn-icon/stacked-glyphs`](findings.md#drawn-icon) (warning), [`drawn-text/no-alternative`](findings.md#drawn-text) (warning), [`figure-alt/blank-replacement`](findings.md#figure-alt), [`figure-alt/missing`](findings.md#figure-alt), [`figure-background/paragraph`](findings.md#figure-background) (warning), [`formula-alt/blank-replacement`](findings.md#formula-alt), [`formula-alt/missing`](findings.md#formula-alt), [`scanned-page/hidden-text`](findings.md#scanned-page) (warning), [`scanned-page/no-text`](findings.md#scanned-page) (warning), [`tagged-drawing/no-figure`](findings.md#tagged-drawing) (warning), [`tagged-image/no-alternative`](findings.md#tagged-image) (warning), [`text-alt/present`](findings.md#text-alt) (warning), [`unicode-mapping/invalid`](findings.md#unicode-mapping), [`unicode-mapping/other-character`](findings.md#unicode-mapping) (warning), [`unicode-mapping/other-letters`](findings.md#unicode-mapping), [`unicode-mapping/private-use`](findings.md#unicode-mapping) (warning), [`unicode-mapping/replacement`](findings.md#unicode-mapping), [`unicode-mapping/unmapped`](findings.md#unicode-mapping) |
| 1.2.1 | Audio-only and Video-only (Prerecorded) | [`media/film`](findings.md#media) (warning), [`media/sound`](findings.md#media) (warning) |
| 1.2.2 | Captions (Prerecorded) | [`media/film`](findings.md#media) (warning) |
| 1.2.3 | Audio Description or Media Alternative (Prerecorded) | [`media/film`](findings.md#media) (warning) |
| 1.2.5 | Audio Description (Prerecorded) | [`media/film`](findings.md#media) (warning) |
| 1.3.1 | Info and Relationships | [`actual-text/blank`](findings.md#actual-text) (warning), [`annotation-tagging/untagged`](findings.md#annotation-tagging), [`annotation-tagging/wrong-element`](findings.md#annotation-tagging), [`artifact-text/header-title`](findings.md#artifact-text) (warning), [`artifact-text/in-body`](findings.md#artifact-text) (warning), [`artifact-text/only-sentence`](findings.md#artifact-text) (warning), [`content-tagging/untagged-image`](findings.md#content-tagging), [`content-tagging/untagged-path`](findings.md#content-tagging), [`content-tagging/untagged-shading`](findings.md#content-tagging), [`content-tagging/untagged-text`](findings.md#content-tagging), [`encryption-access/blocked`](findings.md#encryption-access), [`header-cells/contradictory-scope`](findings.md#header-cells) (warning), [`header-cells/group-row`](findings.md#header-cells) (warning), [`header-cells/outside-table`](findings.md#header-cells) (warning), [`header-cells/row-column`](findings.md#header-cells) (warning), [`header-cells/unassociated`](findings.md#header-cells), [`header-cells/unknown`](findings.md#header-cells), [`heading-levels/skipped`](findings.md#heading-levels) (warning), [`heading-start/empty`](findings.md#heading-start) (warning), [`heading-text/in-list`](findings.md#heading-text) (warning), [`heading-text/in-paragraph`](findings.md#heading-text) (warning), [`heading-text/in-text`](findings.md#heading-text) (warning), [`heading-text/paragraph`](findings.md#heading-text) (warning), [`heading-text/split`](findings.md#heading-text) (warning), [`heading-text/title-level`](findings.md#heading-text) (warning), [`link-tagging/untagged`](findings.md#link-tagging), [`link-tagging/wrong-element`](findings.md#link-tagging), [`list-label/in-body`](findings.md#list-label) (warning), [`list-tagging/continuation`](findings.md#list-tagging) (warning), [`list-tagging/flattened-sublist`](findings.md#list-tagging) (warning), [`list-tagging/in-paragraph`](findings.md#list-tagging) (warning), [`list-tagging/nested-list`](findings.md#list-tagging) (warning), [`list-tagging/paragraphs`](findings.md#list-tagging) (warning), [`list-tagging/split`](findings.md#list-tagging) (warning), [`list-tagging/table-split`](findings.md#list-tagging) (warning), [`math-tagging/plain-text`](findings.md#math-tagging) (warning), [`nesting`](findings.md#nesting), [`note-tagging/untagged`](findings.md#note-tagging) (warning), [`note-text/several`](findings.md#note-text) (warning), [`paragraph-text/several`](findings.md#paragraph-text) (warning), [`paragraph-text/split`](findings.md#paragraph-text) (warning), [`role-map-custom/unmapped`](findings.md#role-map-custom), [`role-map-cycle/circular`](findings.md#role-map-cycle), [`role-map-meaning/caption`](findings.md#role-map-meaning) (warning), [`role-map-meaning/heading`](findings.md#role-map-meaning) (warning), [`struck-text/unmarked`](findings.md#struck-text) (warning), [`structure-tree/missing`](findings.md#structure-tree), [`table-cells/missing`](findings.md#table-cells) (warning), [`table-cells/one-line`](findings.md#table-cells) (warning), [`table-shape/irregular-row`](findings.md#table-shape) (warning), [`table-shape/missing-row-span`](findings.md#table-shape) (warning), [`table-shape/split-rows`](findings.md#table-shape) (warning), [`table-tagging/in-figure`](findings.md#table-tagging) (warning), [`table-tagging/paragraphs`](findings.md#table-tagging) (warning), [`tagged-flag/off`](findings.md#tagged-flag), [`toc-tagging/paragraphs`](findings.md#toc-tagging) (warning), [`widget-tagging/untagged`](findings.md#widget-tagging), [`widget-tagging/wrong-element`](findings.md#widget-tagging) |
| 1.3.2 | Meaningful Sequence | [`reading-order/across-columns`](findings.md#reading-order) (warning), [`reading-order/fields-before-labels`](findings.md#reading-order) (warning), [`reading-order/fields-upwards`](findings.md#reading-order) (warning), [`reading-order/figure-section`](findings.md#reading-order) (warning), [`reading-order/in-paragraph`](findings.md#reading-order) (warning), [`reading-order/labels-before-values`](findings.md#reading-order) (warning), [`reading-order/line-interrupted`](findings.md#reading-order) (warning), [`reading-order/list-items`](findings.md#reading-order) (warning), [`reading-order/paired-columns`](findings.md#reading-order) (warning), [`reading-order/row-blocks`](findings.md#reading-order) (warning), [`reading-order/sidebar`](findings.md#reading-order) (warning), [`reading-order/table-cells`](findings.md#reading-order) (warning), [`reading-order/upwards`](findings.md#reading-order) (warning), [`spaced-text/letters`](findings.md#spaced-text) (warning) |
| 1.4.1 | Use of Color | [`link-color/similar`](findings.md#link-color), [`link-color/unstyled`](findings.md#link-color) (warning) |
| 1.4.2 | Audio Control | [`media/starts-by-itself`](findings.md#media) (warning) |
| 1.4.3 | Contrast (Minimum) | [`text-contrast/artifact`](findings.md#text-contrast) (warning), [`text-contrast/below-aa`](findings.md#text-contrast) |
| 1.4.5 | Images of Text | [`drawn-text/inline-figure`](findings.md#drawn-text) (warning), [`drawn-text/no-alternative`](findings.md#drawn-text) (warning), [`scanned-page/hidden-text`](findings.md#scanned-page) (warning), [`scanned-page/no-text`](findings.md#scanned-page) (warning) |
| 1.4.11 | Non-text Contrast | [`field-outline/low-contrast`](findings.md#field-outline) |
| 2.2.1 | Timing Adjustable | [`time-limit/page`](findings.md#time-limit) (warning), [`time-limit/script`](findings.md#time-limit) (warning) |
| 2.2.2 | Pause, Stop, Hide | [`media/starts-by-itself`](findings.md#media) (warning) |
| 2.3.1 | Three Flashes or Below Threshold | [`media/film`](findings.md#media) (warning) |
| 2.4.2 | Page Titled | [`document-title/missing`](findings.md#document-title), [`title-display/off`](findings.md#title-display), [`title-quality/looks-generated`](findings.md#title-quality) (warning), [`title-quality/placeholder`](findings.md#title-quality) (warning) |
| 2.4.3 | Focus Order | [`tab-order/not-stated`](findings.md#tab-order), [`tab-order/not-structure`](findings.md#tab-order) |
| 2.4.4 | Link Purpose (In Context) | [`link-area/partial`](findings.md#link-area) (warning), [`link-name/missing`](findings.md#link-name), [`note-reference/none`](findings.md#note-reference) (warning), [`toc-target/invalid`](findings.md#toc-target) (warning), [`toc-target/not-a-heading`](findings.md#toc-target) (warning), [`toc-target/wrong-heading`](findings.md#toc-target) (warning), [`url-text/no-link`](findings.md#url-text) |
| 2.4.5 | Multiple Ways | [`bookmarks/missing`](findings.md#bookmarks), [`toc-link/missing`](findings.md#toc-link) (warning), [`toc-link/multiple`](findings.md#toc-link) (warning) |
| 2.4.6 | Headings and Labels | [`heading-text/in-list`](findings.md#heading-text) (warning), [`heading-text/in-paragraph`](findings.md#heading-text) (warning), [`heading-text/in-text`](findings.md#heading-text) (warning), [`heading-text/paragraph`](findings.md#heading-text) (warning), [`heading-text/split`](findings.md#heading-text) (warning), [`heading-text/title-level`](findings.md#heading-text) (warning), [`headings/none`](findings.md#headings) (warning) |
| 3.1.1 | Language of Page | [`language-script/other`](findings.md#language-script) (warning), [`language-words/other`](findings.md#language-words) (warning), [`page-language/irregular`](findings.md#page-language) (warning), [`page-language/malformed`](findings.md#page-language), [`page-language/missing`](findings.md#page-language), [`page-language/private`](findings.md#page-language), [`page-language/unknown`](findings.md#page-language) |
| 3.1.2 | Language of Parts | [`actual-text-language/undetermined`](findings.md#actual-text-language), [`alt-language/undetermined`](findings.md#alt-language), [`annotation-language/undetermined`](findings.md#annotation-language), [`bookmark-language/undetermined`](findings.md#bookmark-language), [`expansion-language/undetermined`](findings.md#expansion-language), [`field-name-language/undetermined`](findings.md#field-name-language), [`language-script/other`](findings.md#language-script) (warning), [`language-words/other`](findings.md#language-words) (warning), [`part-language/irregular`](findings.md#part-language) (warning), [`part-language/malformed`](findings.md#part-language), [`part-language/private`](findings.md#part-language) (warning), [`part-language/unknown`](findings.md#part-language), [`text-language/undetermined`](findings.md#text-language) |
| 3.2.1 | On Focus | [`change-on-focus/leaves`](findings.md#change-on-focus), [`change-on-focus/unexpected`](findings.md#change-on-focus) (warning) |
| 3.2.2 | On Input | [`change-on-input/unexpected`](findings.md#change-on-input) (warning) |
| 4.1.2 | Name, Role, Value | [`field-name-quality/placeholder`](findings.md#field-name-quality) (warning), [`field-name/missing`](findings.md#field-name), [`link-name/missing`](findings.md#link-name) |

</details>
