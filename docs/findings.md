# Findings and how to fix them

<!-- Written by scripts/findings.mjs. Change docs/findings-fixes.json instead. -->

All problems that PAVE finds in a PDF, with the clause of the standard behind each, and what to do about it. The heading is the part of the `id` in a report before the slash, so `heading-levels/skipped` is under [heading-levels](#heading-levels).

It is best to correct the source document, such as the Word file, and to export it again. Where the text names an entry such as `/Alt`, it is one of the PDF itself, for programs that write or repair PDFs.

- **Fails** means that the file does not pass the standard.
- **Is a warning** means that a person should look at it. It fails nothing.
- **Was not checked** means that something in the file stopped the check. [Limits](limits.md) says when this happens.

- [Document and metadata](#document-and-metadata)
- [Languages](#languages)
- [Tags and structure](#tags-and-structure)
- [Headings and paragraphs](#headings-and-paragraphs)
- [Lists](#lists)
- [Tables](#tables)
- [Figures, formulas and media](#figures-formulas-and-media)
- [Links and annotations](#links-and-annotations)
- [Forms](#forms)
- [Notes and tables of contents](#notes-and-tables-of-contents)
- [Contrast](#contrast)
- [Fonts and characters](#fonts-and-characters)
- [Attachments, layers and other files](#attachments-layers-and-other-files)
- [Damaged files](#damaged-files)

## Document and metadata

### document-title

- `document-title/missing` fails PDF/UA and WCAG: Document has no title (dc:title) in its XMP metadata.

**Fix:** Write the title into the document properties, so that the XMP metadata has a `dc:title`.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 06-003; WCAG 2.2, 2.4.2 (A)

### title-display

- `title-display/off` fails PDF/UA and WCAG: Window shows the file name instead of the document title.

**Fix:** Set `/DisplayDocTitle` in `/ViewerPreferences` to `true`. In Acrobat: Document Properties, Initial View, Show: Document Title.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 07-001; Matterhorn 07-002; WCAG 2.2, 2.4.2 (A)

### title-quality

- `title-quality/looks-generated` is a warning: Document title looks like a file name or path.

**Fix:** Write a title for readers, such as "Budget 2027" instead of `budget_final2.docx`.

Clauses: Matterhorn 06-004; WCAG 2.2, 2.4.2 (A)

### xmp-metadata

- `xmp-metadata/missing` fails PDF/UA: Document has no XMP metadata.

**Fix:** Export the file with metadata, or add a `/Metadata` stream with XMP to the document catalog.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 06-001

### pdfua-identifier

- `pdfua-identifier/edition` fails PDF/UA: Document does not name the edition of PDF/UA-2 that it follows (pdfuaid:rev 2024).
  **Fix:** Add `pdfuaid:rev` with the value `2024` to the XMP metadata.
- `pdfua-identifier/missing` fails PDF/UA: Document does not declare itself as PDF/UA-1 in its XMP metadata.
  **Fix:** When everything else is right, add `pdfuaid:part` with the value `1` to the XMP metadata.
- `pdfua-identifier/other-part` fails PDF/UA: Document declares an unknown part of PDF/UA.
  **Fix:** Set `pdfuaid:part` in the XMP metadata to `1` or `2`.
- `pdfua-identifier/wrong-prefix` fails PDF/UA: PDF/UA amendment or corrigendum entry does not use the pdfuaid prefix.
  **Fix:** Use the prefix `pdfuaid` for the entries of the PDF/UA namespace in the XMP metadata.

Clauses: ISO 14289-2:2024, 5; ISO 14289-1:2014, 5; Matterhorn 06-002

### pdf-version

- `pdf-version/not-1` fails PDF/UA: File is not PDF 1.0 to 1.7, which PDF/UA-1 requires.
  **Fix:** Save the file as PDF 1.7, or declare PDF/UA-2, which is made for PDF 2.0, and meet its rules.
- `pdf-version/not-2` fails PDF/UA: File is not PDF 2.0, which PDF/UA-2 requires.
  **Fix:** Save the file as PDF 2.0, or declare PDF/UA-1 instead of PDF/UA-2.

Clauses: ISO 14289-1:2014, 6.1; ISO 14289-2:2024, 6.1

### bookmarks

- `bookmarks/missing` fails quality: Document has headings and several pages, but no bookmarks.

**Fix:** Make bookmarks from the headings. Word, LibreOffice and InDesign can do this when they export.

Clauses: WCAG 2.2, 2.4.5 (AA)

### encryption-access

- `encryption-access/blocked` fails PDF/UA and WCAG: Security settings keep assistive technology from reading the text.

**Fix:** Allow access for assistive technology in the security settings (bit 10 of `/P`), or remove the security.

Clauses: ISO 14289-1:2014, 7.16; Matterhorn 26-002; WCAG 2.2, 1.3.1 (A)

### time-limit

- `time-limit/page` is a warning: Presentation goes on to the next page by itself (/Dur).
- `time-limit/script` is a warning: Script starts a timer, which may be a time limit or make something flicker.

**Fix:** Let readers go on by themselves: remove `/Dur` from the page or the timer from the script, or let them turn it off.

Clauses: WCAG 2.2, 2.2.1 (A); Matterhorn 03-003; Matterhorn 29-001

### scanned-page

- `scanned-page/hidden-text` is a warning: Page shows only an image; check that its hidden text says the same.
  **Fix:** Compare the hidden text with the picture, and correct the mistakes of the text recognition.
- `scanned-page/no-text` is a warning: Page shows only an image and has no text; check what the image shows.
  **Fix:** Recognise the text of the scan (OCR), then correct and tag it. If the page is a picture, tag it as a Figure with an `/Alt`.

Clauses: Matterhorn 08-001; WCAG 2.2, 1.1.1 (A); WCAG 2.2, 1.4.5 (AA)

### off-page-content

- `off-page-content/tagged` is a warning: Tagged content lies outside the visible page.

**Fix:** Remove the content outside the page, or mark it as an artifact.

Clauses: Matterhorn 01-001

## Languages

### document-language

- `document-language/irregular` is a warning for PDF/UA: Document language uses an old "i-" registration that few tools support.
- `document-language/malformed` fails PDF/UA: Document language is not a valid language tag.
- `document-language/private` fails PDF/UA: Document language is a private code that other software cannot interpret.
- `document-language/unknown` fails PDF/UA: Document language is not a registered language code.

**Fix:** Set `/Lang` in the document catalog to a registered language tag, such as `en-US` or `es`.

Clauses: ISO 14289-1:2014, 7.2; ISO 32000-1:2008, 14.9.2

### page-language

- `page-language/irregular` is a warning for WCAG: Document language uses an old "i-" registration that few tools support.
- `page-language/malformed` fails WCAG: Document language is not a valid language tag.
- `page-language/missing` fails WCAG: Document does not declare its language (/Lang).
- `page-language/private` fails WCAG: Document language is a private code that other software cannot interpret.
- `page-language/unknown` fails WCAG: Document language is not a registered language code.

**Fix:** Set `/Lang` in the document catalog to a registered language tag, such as `en-US` or `es`.

Clauses: WCAG 2.2, 3.1.1 (A)

### part-language

- `part-language/irregular` is a warning for PDF/UA and WCAG: Language of part of the content uses an old "i-" registration that few tools support.
- `part-language/malformed` fails PDF/UA and WCAG: Language of part of the content is not a valid language tag.
- `part-language/private` is a warning for PDF/UA and WCAG: Language of part of the content is a private code that other software cannot interpret.
- `part-language/unknown` fails PDF/UA and WCAG: Language of part of the content is not a registered language code.
- `part-language/zero-byte` fails PDF/UA: Language of part of the content ends with a zero byte, which a language tag may not have.

**Fix:** Correct the `/Lang` of the structure element or of the marked content to a registered language tag, such as `fr`.

Clauses: ISO 14289-1:2014, 7.2; ISO 32000-1:2008, 14.9.2; WCAG 2.2, 3.1.2 (AA)

### text-language

- `text-language/undetermined` fails PDF/UA and WCAG: Language of this text is not declared.

**Fix:** Set `/Lang` in the document catalog. For text in another language, set it on the structure element of this text.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-001; WCAG 2.2, 3.1.2 (AA)

### language-words

- `language-words/other` is a warning: Text is not in its declared language.

**Fix:** If all of the document is in this language, set `/Lang` in the document catalog, in most programs with the language of the document. If it is only a part of the text, mark that part with its language, and the program writes `/Lang` for it. Replace a text such as "Lorem ipsum" with a real one.

Clauses: Matterhorn 11-007; WCAG 2.2, 3.1.1 (A); WCAG 2.2, 3.1.2 (AA)

### language-script

- `language-script/other` is a warning: Text is not in the script of its declared language.

**Fix:** Set `/Lang` on the text in the other language, for example with a Span around it.

Clauses: Matterhorn 11-007; WCAG 2.2, 3.1.1 (A); WCAG 2.2, 3.1.2 (AA)

### alt-language

- `alt-language/undetermined` fails PDF/UA and WCAG: Language of the alternative text is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element with the `/Alt`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-002; WCAG 2.2, 3.1.2 (AA)

### actual-text-language

- `actual-text-language/undetermined` fails PDF/UA and WCAG: Language of the replacement text (/ActualText) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element with the `/ActualText`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-002; WCAG 2.2, 3.1.2 (AA)

### expansion-language

- `expansion-language/undetermined` fails PDF/UA and WCAG: Language of the abbreviation expansion (/E) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element with the `/E`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-002; WCAG 2.2, 3.1.2 (AA)

### annotation-language

- `annotation-language/undetermined` fails PDF/UA and WCAG: Language of the annotation description (/Contents) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element of the annotation.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-004; WCAG 2.2, 3.1.2 (AA)

### field-name-language

- `field-name-language/undetermined` fails PDF/UA and WCAG: Language of the form field description (/TU) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element of the form field.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-005; WCAG 2.2, 3.1.2 (AA)

### bookmark-language

- `bookmark-language/undetermined` fails PDF/UA and WCAG: Language of the bookmark titles is not declared.

**Fix:** Set `/Lang` in the document catalog.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-003; WCAG 2.2, 3.1.2 (AA)

### metadata-language

- `metadata-language/undetermined` fails PDF/UA: Language of the title, description, or rights text in the metadata is not declared.

**Fix:** Set `/Lang` in the document catalog, or give these texts in the XMP metadata an `xml:lang`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-006

## Tags and structure

### structure-tree

- `structure-tree/missing` fails PDF/UA and WCAG: Document has no structure tree (/StructTreeRoot).
  **Fix:** Export the file with tags. In Word: Options, "Document structure tags for accessibility". In LibreOffice: "Universal Accessibility (PDF/UA)". In InDesign: "Create Tagged PDF". A finished file can be tagged by hand, for example in Acrobat.
- `structure-tree/not-checked` was not checked for PDF/UA, WCAG and quality: Structure elements nested too deeply could not be checked.
  **Fix:** Nest the structure elements less deeply. [Limits](limits.md) says how deep they can be.

Clauses: ISO 14289-1:2014, 7.1; ISO 32000-1:2008, 14.7.2; WCAG 2.2, 1.3.1 (A)

### tagged-flag

- `tagged-flag/off` fails PDF/UA and WCAG: Document does not declare itself as tagged.

**Fix:** Set `/Marked` in `/MarkInfo` of the document catalog to `true`, if the file has tags.

Clauses: ISO 14289-1:2014, 6.2; WCAG 2.2, 1.3.1 (A)

### tag-suspects

- `tag-suspects/present` fails PDF/UA: Document says its own tagging may be wrong (/Suspects true).

**Fix:** Check the tags, then set `/Suspects` in `/MarkInfo` to `false`.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-007

### document-element

- `document-element/missing` fails PDF/UA: Structure tree does not have one Document element at its top.
- `document-element/namespace` fails PDF/UA: Document element at the top is not of the PDF 2.0 namespace.

**Fix:** Put one Document element at the top of the structure tree, with all others in it. For PDF/UA-2 it needs the namespace of PDF 2.0.

Clauses: ISO 14289-2:2024, 8.2.5.2

### content-tagging

- `content-tagging/untagged-image` fails PDF/UA and WCAG: Image is neither tagged nor marked as an artifact.
- `content-tagging/untagged-path` fails PDF/UA and WCAG: Line art is neither tagged nor marked as an artifact.
- `content-tagging/untagged-shading` fails PDF/UA and WCAG: Colour gradient is neither tagged nor marked as an artifact.
- `content-tagging/untagged-text` fails PDF/UA and WCAG: Text is neither tagged nor marked as an artifact.

**Fix:** Tag the content if it tells readers something, for example as P or Figure. Otherwise mark it as an artifact.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-005; WCAG 2.2, 1.3.1 (A)

### content-placement

- `content-placement/not-allowed` fails PDF/UA: Content sits directly in an element that may only hold other elements.
- `content-placement/questionable` is a warning for PDF/UA: Content sits directly in a grouping element instead of a paragraph or similar.

**Fix:** Put the content into a P or another element for content, inside the grouping element.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 09-002; ISO 32000-1:2008, 14.8.4

### artifact-nesting

- `artifact-nesting/inside-tagged` fails PDF/UA: Artifact sits inside tagged content.

**Fix:** End the tagged content before the artifact starts, and start it again after it.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-003

### tagged-nesting

- `tagged-nesting/inside-artifact` fails PDF/UA: Tagged content sits inside an artifact.

**Fix:** Take the tagged content out of the artifact, or make all of it an artifact.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-004

### artifact-text

- `artifact-text/in-body` is a warning: Body text is marked as an artifact, so assistive technology skips it.

**Fix:** If readers need the text, tag it, for example as P. If it only decorates or repeats something, leave it.

Clauses: Matterhorn 01-002; WCAG 2.2, 1.3.1 (A)

### running-header

- `running-header/tagged` is a warning for PDF/UA: Text in the margin is the same on several pages but is tagged as content; a running header or footer must be an artifact.

**Fix:** Mark headers, footers and page numbers as artifacts.

Clauses: ISO 14289-1:2014, 7.8; Matterhorn 18-001

### blank-element

- `blank-element/whitespace` is a warning: Structure element holds nothing but whitespace.

**Fix:** Delete the empty element. In the source document, use spacing instead of empty paragraphs.

Clauses: Matterhorn 01-006

### nesting

- `nesting-…/at-root` is a warning for PDF/UA: Element is not inside any other structure element.
- `nesting-…/not-allowed` fails PDF/UA and WCAG: Element is not allowed inside its parent element.
- `nesting-…/not-root` is a warning for PDF/UA: Document element is nested inside another structure element.
- `nesting-…/unusual` is a warning for PDF/UA: Element is unusual inside its parent element.

**Fix:** Move the element to a parent that may hold it, or give it another type. For example, LI belongs into L, TR into Table or TBody, and TD into TR.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 09-002; ISO 32000-1:2008, 14.8.4; Matterhorn 09-005; Matterhorn 09-004; Matterhorn 09-006; ISO/TS 32005:2023; WCAG 2.2, 1.3.1 (A); Matterhorn 09-007; Matterhorn 09-008

### role-map-custom

- `role-map-custom/unmapped` fails PDF/UA and WCAG: Custom structure type is not mapped to a standard type.

**Fix:** Map the type to a standard one in `/RoleMap`, for example `/Intro` to `/P`, or use a standard type for the element.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 02-001; WCAG 2.2, 1.3.1 (A); ISO 14289-2:2024, 8.2.4

### role-map-cycle

- `role-map-cycle/circular` fails PDF/UA and WCAG: Role map sends a structure type back to itself.

**Fix:** Correct `/RoleMap`, so that each type leads to a standard one and none leads back to itself.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 02-003; WCAG 2.2, 1.3.1 (A)

### role-map-standard

- `role-map-standard/remapped` fails PDF/UA: Role map changes the meaning of a standard type.

**Fix:** Remove the entry from `/RoleMap`. Standard types keep their meaning.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 02-004

### role-map-meaning

- `role-map-meaning/caption` is a warning for PDF/UA and WCAG: Type with the name of a caption is mapped to a paragraph.
  **Fix:** Map the type to `/Caption` in `/RoleMap`, and put it next to or into the Figure or the Table that it belongs to.
- `role-map-meaning/heading` is a warning for PDF/UA and WCAG: Type with the name of a heading is mapped to a paragraph.
  **Fix:** Map the type to its level in `/RoleMap`, for example `/Heading#201` to `/H1`. In InDesign: Paragraph Style Options, Export Tagging, PDF. If the text is no heading, use another style for it.

Clauses: ISO 14289-1:2014, 7.3; Matterhorn 02-002; Matterhorn 13-003; WCAG 2.2, 1.3.1 (A); ISO 14289-1:2014, 7.1

### role-map-namespace

- `role-map-namespace/same` fails PDF/UA: Structure type is mapped to another type of its own namespace.

**Fix:** Map the type to one of another namespace in `/RoleMapNS`.

Clauses: ISO 14289-2:2024, 8.2.4

### article-thread

- `article-thread/other-order` is a warning for PDF/UA: Thread of an article has another order than the tags; a person has to check which one is right.

**Fix:** Look at the order of the thread and of the tags, and correct the one that a person would not follow.

Clauses: ISO 14289-1:2014, 7.12; Matterhorn 22-001

### reading-order

- `reading-order/across-columns` is a warning for PDF/UA and WCAG: Lines go on after a gap like the one between two columns or in a table; a person has to check the reading order.
  **Fix:** If the page has columns there, tag the whole first column before the second one. If it is a table, tag it as one, with TR, TH and TD.
- `reading-order/in-paragraph` is a warning for PDF/UA and WCAG: Text of a paragraph is read after text that it is above or in front of; a person has to check the reading order.
  **Fix:** Look at the order of the tags, and put them into the order in which a person would read the page.
- `reading-order/upwards` is a warning for PDF/UA and WCAG: The tags of a page mostly lead from the bottom to the top; a person has to check the reading order.
  **Fix:** Look at the order of the tags, and put them into the order in which a person would read the page.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 09-001; WCAG 2.2, 1.3.2 (A)

### struct-parent

- `struct-parent/mismatch` fails PDF/UA: Structure element names a parent (/P) that does not list it as a kid.
- `struct-parent/missing` fails PDF/UA: Structure element does not name its parent (/P).

**Fix:** Set `/P` of the structure element to the element that has it as a kid. Programs usually write this right when they save the file again.

Clauses: ISO 14289-1:2014, 7.1; ISO 32000-1:2008, Table 323

### parent-tree

- `parent-tree/absent` fails PDF/UA: Structure tree has tagged content but no parent tree (/ParentTree).
- `parent-tree/annotation-key-missing` fails PDF/UA: Tagged annotation has no /StructParent key.
- `parent-tree/entry-invalid` fails PDF/UA: Parent tree entry is not a structure element.
- `parent-tree/entry-mismatch` fails PDF/UA: Parent tree points to a different structure element than the one that owns this content.
- `parent-tree/entry-missing` fails PDF/UA: Parent tree has no entry for this /StructParents key.
- `parent-tree/malformed` fails PDF/UA: Structural parent tree is no valid number tree.
- `parent-tree/mcid-missing` fails PDF/UA: Parent tree has no entry for this marked-content identifier.
- `parent-tree/page-key-missing` fails PDF/UA: Page with tagged content has no /StructParents key.

**Fix:** Save the file again with a program that writes the whole `/ParentTree`. Pages with tagged content need `/StructParents`, tagged annotations need `/StructParent`, and the tree leads from these numbers to the structure elements.

Clauses: ISO 14289-1:2014, 7.1; ISO 32000-1:2008, 14.7.4.4

### reused-form

- `reused-form/tagged-content` fails PDF/UA: Form with tagged content is painted more than once.

**Fix:** Paint the content on each page itself, or do not tag it inside a form XObject that is used more than once.

Clauses: ISO 14289-1:2014, 7.20; Matterhorn 30-002; ISO 32000-1:2008, 14.7.4.2

### structure-destination

- `structure-destination/at-opening` fails PDF/UA: Document opens at a place on a page, not at a structure element.
- `structure-destination/of-bookmark` fails PDF/UA: Bookmark leads to a place on a page, not to a structure element.
- `structure-destination/of-link` fails PDF/UA: Link leads to a place on a page, not to a structure element.

**Fix:** Let the link, the bookmark or the opening action name a structure element: `/SD` of the action, or a structure destination.

Clauses: ISO 14289-2:2024, 8.8

## Headings and paragraphs

### headings

- `headings/none` is a warning: Document has no headings.

**Fix:** Use the heading styles of your program for titles and sections, then export the file with tags. If the report has `heading-text` findings, they show the lines that look like headings.

Clauses: Matterhorn 14-001; WCAG 2.2, 2.4.6 (AA)

### heading-text

- `heading-text/in-list` is a warning: List with one item looks like a heading but is not tagged as one.
  **Fix:** Tag the item as a heading, H1 to H6, without L, LI and LBody. Its number belongs to the text. In the source document, use a heading style with numbers instead of a numbered list.
- `heading-text/in-paragraph` is a warning: Paragraph looks like a heading but is not tagged as one.
  **Fix:** Tag the paragraph as a heading, H1 to H6. In the source document, use a heading style instead of bold text.
- `heading-text/paragraph` is a warning: Heading holds a whole paragraph of text.
  **Fix:** Tag the text as P. Only the title of a section is a heading.
- `heading-text/split` is a warning: Heading goes on in a separate heading element.
  **Fix:** Put the whole heading into one element.
- `heading-text/title-level` is a warning: Title has the same heading level as the parts of the document.
  **Fix:** Keep H1 for the title, and move each other heading one level down: H1 to H2, H2 to H3. In a document for PDF/UA-2, you can also tag the title as Title and leave the headings as they are.

Clauses: Matterhorn 01-006; WCAG 2.2, 1.3.1 (A); WCAG 2.2, 2.4.6 (AA)

### heading-start

- `heading-start/not-h1` fails PDF/UA: Document does not start with a level 1 heading.

**Fix:** Make the first heading an H1.

Clauses: ISO 14289-1:2014, 7.4.2; Matterhorn 14-002

### heading-levels

- `heading-levels/skipped` fails or is a warning for PDF/UA and quality: Heading is more than one level below the heading before it.

**Fix:** Do not leave out a level: H2 comes after H1, and H3 after H2. Choose the level by the meaning of the heading, not by its size.

Clauses: ISO 14289-1:2014, 7.4.2; Matterhorn 14-003; WCAG 2.2, 1.3.1 (A)

### heading-style

- `heading-style/mixed` fails PDF/UA: Document mixes unnumbered (H) and numbered (H1, H2, ...) headings.

**Fix:** Use only H1 to H6 in the whole document, and no H.

Clauses: ISO 14289-1:2014, 7.4.4; Matterhorn 14-007

### heading-per-section

- `heading-per-section/repeated` fails PDF/UA: Section has more than one unnumbered heading (H).

**Fix:** Give each H a Sect of its own, or use H1 to H6.

Clauses: ISO 14289-1:2014, 7.4.4; Matterhorn 14-006

### heading-type

- `heading-type/unnumbered` fails PDF/UA: Heading has no level: PDF/UA-2 allows H1, H2 and so on, but not H.

**Fix:** Use H1 to H6 instead of H.

Clauses: ISO 14289-2:2024, 8.2.5.12

### paragraph-text

- `paragraph-text/several` is a warning: Paragraph element holds more than one paragraph.
  **Fix:** Give each paragraph a P of its own. In the source document, end a paragraph with the Enter key, not with line breaks.
- `paragraph-text/split` is a warning: Sentence goes on in the next paragraph element.
  **Fix:** Put the whole sentence into one P, also if it goes on in the next column or on the next page.

Clauses: Matterhorn 01-006; WCAG 2.2, 1.3.1 (A)

### drawn-text

- `drawn-text/no-alternative` is a warning: Heading or paragraph consists of shapes and has no text.

**Fix:** Use real text with a font instead of outlines, or write the text into `/ActualText`.

Clauses: Matterhorn 13-001; WCAG 2.2, 1.1.1 (A); WCAG 2.2, 1.4.5 (AA)

### text-alt

- `text-alt/present` is a warning: Text element has alternative text, which can hide the text itself from assistive technology.

**Fix:** Remove the `/Alt` from the text element. Assistive technology can read it instead of the text itself.

Clauses: WCAG 2.2, 1.1.1 (A)

## Lists

### list-tagging

- `list-tagging/paragraphs` is a warning: Paragraphs look like a list but are not tagged as one.
  **Fix:** Use the list function of your program, so that the items become L, LI, Lbl and LBody.
- `list-tagging/split` is a warning: List goes on in a separate list element.
  **Fix:** Put all items into one L.

Clauses: ISO 14289-1:2014, 7.6; Matterhorn 16-003; WCAG 2.2, 1.3.1 (A)

### list-body

- `list-body/not-one` fails quality: List item does not have exactly one body (LBody).

**Fix:** Give each LI exactly one LBody, which has the content of the item.

Clauses: Matterhorn 09-005; ISO 32000-1:2008, Table 336

### list-label

- `list-label/in-body` is a warning: Labels of the list items are not tagged as Lbl.

**Fix:** Put the number or the bullet into a Lbl in front of the LBody.

Clauses: Matterhorn 01-006; ISO 32000-1:2008, Table 336; WCAG 2.2, 1.3.1 (A)

### list-numbering

- `list-numbering/missing` fails PDF/UA: Numbered list has no ListNumbering attribute.
- `list-numbering/not-stated` fails PDF/UA: List has labels, but does not state their kind (ListNumbering).
- `list-numbering/other-bullet` is a warning for PDF/UA: List with bullets states another style than its labels have.
- `list-numbering/other-style` is a warning for PDF/UA: Numbered list states another style than its labels have.
- `list-numbering/unnumbered` fails PDF/UA: Numbered list does not state that it is numbered.

**Fix:** Set the attribute `/ListNumbering` of the L to the kind of its labels, such as `Decimal`, `UpperRoman` or `Disc`.

Clauses: ISO 14289-1:2014, 7.6; Matterhorn 16-001; Matterhorn 16-002; ISO 32000-1:2008, Table 347; ISO 14289-2:2024, 8.2.5.25

## Tables

### header-cells

- `header-cells/contradictory-scope` is a warning for PDF/UA and WCAG: Header cell says that it applies to a row or column without data cells (/Scope).
  **Fix:** Set `/Scope` to the direction in which the data cells of this header are: `Column` or `Row`.
- `header-cells/no-scope` fails PDF/UA: Header cell does not say which cells it applies to (/Scope).
  **Fix:** Give the TH a `/Scope`: `Column`, `Row` or `Both`. For complicated tables, name the header cells in `/Headers` of the data cells.
- `header-cells/not-checked` was not checked for PDF/UA and WCAG: Table has too many columns to check which cells its header cells apply to.
  **Fix:** Give each TH a `/Scope`.
- `header-cells/unassociated` fails PDF/UA and WCAG: Header cell does not apply to any data cell.
  **Fix:** Correct the `/Scope` of the header cell. If it is no header, tag it as TD.
- `header-cells/unknown` fails PDF/UA and WCAG: Data cell names a header cell that its table does not have (/Headers).
  **Fix:** Correct the `/Headers` of the data cell. They name an `/ID` that no TH of this table has.

Clauses: ISO 14289-1:2014, 7.5; Matterhorn 15-005; WCAG 2.2, 1.3.1 (A); Matterhorn 15-003

### table-cells

- `table-cells/missing` is a warning: Table has no header cells or no data cells.
  **Fix:** Tag header cells as TH and the others as TD. If the table only arranges things on the page, do not tag it as a table.
- `table-cells/one-line` is a warning: Table has only one row or column and no header cells; a person has to check that it is a table.
  **Fix:** If it is only a box around a text, or things beside each other, do not tag it as a table. Tag what is in it, for example as P. If it is a table, tag its header cells as TH.

Clauses: Matterhorn 15-001; WCAG 2.2, 1.3.1 (A); Matterhorn 15-004

### table-shape

- `table-shape/irregular-row` fails or is a warning for PDF/UA and WCAG: Table row spans a different number of columns than the rest of the table.

**Fix:** Give each row the same number of columns. Cells over several columns or rows need `/ColSpan` or `/RowSpan`.

Clauses: ISO 14289-1:2014, 7.5; WCAG 2.2, 1.3.1 (A); ISO 14289-2:2024, 8.2.5.26

## Figures, formulas and media

### figure-alt

- `figure-alt/blank-replacement` fails WCAG: Replacement text (/ActualText) of figure is blank.
  **Fix:** Write the text of the picture into `/ActualText`. If it has none, remove this entry and write an `/Alt`.
- `figure-alt/missing` fails PDF/UA and WCAG: Figure has no alternative text.
  **Fix:** Write an `/Alt` that says what the figure tells readers. If it only decorates the page, mark it as an artifact.

Clauses: ISO 14289-1:2014, 7.3; Matterhorn 13-004; WCAG 2.2, 1.1.1 (A)

### alt-quality

- `alt-quality/looks-generated` is a warning: Alternative text looks like a file name or path.
- `alt-quality/placeholder` is a warning: Alternative text looks like a placeholder and does not describe the figure.

**Fix:** Write what the figure tells readers, not the name of the file. If it tells them nothing, mark it as an artifact.

Clauses: WCAG 2.2, 1.1.1 (A)

### figure-bbox

- `figure-bbox/missing` fails PDF/UA: Figure on a single page has no bounding box (/BBox).

**Fix:** Give the Figure a Layout attribute `/BBox` with its box on the page.

Clauses: ISO 14289-1:2014, 7.3; ISO 32000-1:2008, 14.8.5.4.3

### tagged-drawing

- `tagged-drawing/no-figure` is a warning: Lines or areas are tagged as content, but not as a Figure.

**Fix:** Mark them as an artifact, if they only decorate the page. If they show something, put them into a Figure with an `/Alt`.

Clauses: Matterhorn 01-001; WCAG 2.2, 1.1.1 (A)

### tagged-image

- `tagged-image/no-alternative` is a warning: Image in the text is not in a Figure and has no alternative text.

**Fix:** Put the image into a Figure with an `/Alt`, or mark it as an artifact.

Clauses: Matterhorn 13-001; WCAG 2.2, 1.1.1 (A)

### formula-alt

- `formula-alt/blank-replacement` fails WCAG: Replacement text (/ActualText) of formula is blank.
  **Fix:** Write the formula into `/ActualText`, or remove this entry and write an `/Alt`.
- `formula-alt/missing` fails PDF/UA and WCAG: Formula has no alternative text.
  **Fix:** Write the formula in words into `/Alt`.

Clauses: ISO 14289-1:2014, 7.7; Matterhorn 17-002; WCAG 2.2, 1.1.1 (A)

### math-tagging

- `math-tagging/outside` fails PDF/UA: MathML is outside any Formula element.

**Fix:** Put the MathML elements into a Formula element.

Clauses: ISO 14289-2:2024, 8.2.5.29

### media

- `media/beep` is a warning for PDF/UA: Script beeps; a person has to check that something else says the same.
  **Fix:** Say the same in words, for example in a message or in the text of the page.
- `media/film` is a warning for PDF/UA and WCAG: Film; a person has to check that it has captions and a description, and that nothing in it flickers.
  **Fix:** Give the film captions and an audio description, or put a transcript next to it that also says what it shows. Nothing may flash more than three times in a second.
- `media/sound` is a warning for PDF/UA and WCAG: Sound; a person has to check that what it says is there in another form, such as a transcript.
  **Fix:** Put a transcript next to the sound.
- `media/starts-by-itself` is a warning for WCAG: Film or sound starts by itself; a person has to check that readers can stop it.
  **Fix:** Let readers start it. Remove the action for opening the page, or set the condition of `/Activation` to `XA`.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 05-003; Matterhorn 03-002; Matterhorn 05-001; WCAG 2.2, 1.2.1 (A); WCAG 2.2, 1.2.2 (A); WCAG 2.2, 1.2.3 (A); WCAG 2.2, 1.2.5 (AA); WCAG 2.2, 2.3.1 (A); Matterhorn 05-002; WCAG 2.2, 1.4.2 (A); WCAG 2.2, 2.2.2 (A)

### media-clip-alt

- `media-clip-alt/blank` fails PDF/UA: Media clip alternate text (/Alt) is blank.
- `media-clip-alt/missing` fails PDF/UA: Media clip has no alternate text (/Alt).

**Fix:** Write what the clip shows into `/Alt` of its media clip data.

Clauses: ISO 14289-1:2014, 7.18.6.2; Matterhorn 28-015; ISO 32000-1:2008, Table 274

### media-clip-type

- `media-clip-type/missing` fails PDF/UA: Media clip has no content type (/CT).

**Fix:** Set `/CT` of the media clip data to its type, such as `video/mp4`.

Clauses: ISO 14289-1:2014, 7.18.6.2; Matterhorn 28-014; ISO 32000-1:2008, Table 274

## Links and annotations

### link-tagging

- `link-tagging/untagged` fails PDF/UA and WCAG: Link is outside any Link structure element.
- `link-tagging/wrong-element` fails PDF/UA and WCAG: Link is outside any Link structure element.

**Fix:** Put the link and its text into one Link element, with an object reference (`/OBJR`) to the annotation.

Clauses: ISO 14289-1:2014, 7.18.5; Matterhorn 28-011; WCAG 2.2, 1.3.1 (A)

### link-description

- `link-description/blank` fails PDF/UA: Link description (/Contents) is blank.
- `link-description/missing` fails PDF/UA: Link has no description (/Contents).

**Fix:** Write where the link leads into `/Contents` of its annotation.

Clauses: ISO 14289-1:2014, 7.18.5; Matterhorn 28-012; ISO 32000-1:2008, 14.9.3

### link-name

- `link-name/missing` fails WCAG: Link has no text, no text alternative, and no description.

**Fix:** Put the text of the link into its Link element. If a picture is the link, give it an `/Alt`.

Clauses: WCAG 2.2, 4.1.2 (A); WCAG 2.2, 2.4.4 (A)

### link-target

- `link-target/mixed` fails PDF/UA: Links to different targets share one element.

**Fix:** Use one Link element for each target.

Clauses: ISO 14289-2:2024, 8.2.5.20

### link-color

- `link-color/similar` fails WCAG: Link differs from the text around it only by a similar colour.

**Fix:** Underline links, or choose a colour that has a contrast of at least 3:1 to the text around them.

Clauses: WCAG 2.2, 1.4.1 (A)

### link-map

- `link-map/on-server` is a warning for PDF/UA: Link sends the place of the mouse pointer to a server (/IsMap); readers need another way to do the same.

**Fix:** Use a link for each area of the picture instead of a map on a server.

Clauses: ISO 14289-1:2014, 7.18.5; Matterhorn 28-013

### url-text

- `url-text/no-link` fails quality: Web address in the text is not a link.

**Fix:** Make the web address a link, or write a text with a link instead of it.

Clauses: WCAG 2.2, 2.4.4 (A)

### annotation-alt

- `annotation-alt/blank` fails PDF/UA and WCAG: Annotation description (/Contents) is blank.
  **Fix:** Write a short description into `/Contents` of the annotation.
- `annotation-alt/different` fails PDF/UA: Annotation and its structure element have different descriptions (/Contents and /Alt).
  **Fix:** Write the same text into `/Contents` of the annotation and `/Alt` of its structure element, or remove one of them.
- `annotation-alt/missing` fails PDF/UA and WCAG: Annotation has no description.
  **Fix:** Write a short description into `/Contents` of the annotation.

Clauses: ISO 14289-1:2014, 7.18.1; Matterhorn 28-004; WCAG 2.2, 1.1.1 (A); ISO 14289-2:2024, 8.9.4.2

### annotation-tagging

- `annotation-tagging/untagged` fails PDF/UA and WCAG: Annotation is outside any Annot structure element.
- `annotation-tagging/wrong-element` fails PDF/UA and WCAG: Annotation is outside any Annot structure element.

**Fix:** Put the annotation into an Annot element, with an object reference (`/OBJR`) to it.

Clauses: ISO 14289-1:2014, 7.18.1; Matterhorn 28-002; WCAG 2.2, 1.3.1 (A); ISO 14289-2:2024, 8.9.2.3

### annotation-type

- `annotation-type/forbidden` fails PDF/UA: Page has an annotation of a type that PDF/UA-2 forbids.
  **Fix:** Remove the Sound or Movie annotation. PDF 2.0 has RichMedia and Screen annotations for this.
- `annotation-type/missing` fails PDF/UA: Annotation does not say what type it is (/Subtype).
  **Fix:** Give the annotation its `/Subtype`.

Clauses: ISO 14289-2:2024, 8.9.2.4.11; ISO 14289-1:2014, 6.1; ISO 32000-1:2008, 12.5.2

### annotations

- `annotations/not-checked` was not checked for PDF/UA, WCAG and quality: Pages share long lists of annotations, which were not checked on all of them.

**Fix:** Give each page a list of annotations of its own. [Limits](limits.md) says how many are read.

### hidden-annotation

- `hidden-annotation/tagged` fails PDF/UA: Annotation that is never shown is tagged as content.

**Fix:** Remove the hidden annotation from the structure tree, or show it.

Clauses: ISO 14289-2:2024, 8.9.2.2

### popup-tagging

- `popup-tagging/tagged` fails PDF/UA: Popup window of a comment is tagged as content.

**Fix:** Remove the Popup annotation from the structure tree. The comment that it belongs to is enough.

Clauses: ISO 14289-2:2024, 8.9.2.4.9

### printer-mark

- `printer-mark/content` fails PDF/UA: Printer's mark paints something that is not marked as an artifact.
- `printer-mark/not-checked` was not checked for PDF/UA: What a printer's mark paints could not be read.
- `printer-mark/tagged` fails PDF/UA: Printer's mark is tagged as content; it must be an artifact.

**Fix:** Mark what the printer's mark paints as an artifact, and keep it out of the structure tree.

Clauses: ISO 14289-1:2014, 7.18.8; Matterhorn 28-018; Matterhorn 28-017

### trap-network

- `trap-network/present` fails PDF/UA: Page has a trap network annotation, which PDF/UA forbids.

**Fix:** Remove the TrapNet annotation. Only printing houses need it.

Clauses: ISO 14289-1:2014, 7.18.2; Matterhorn 28-007

### tab-order

- `tab-order/not-stated` fails PDF/UA and WCAG: Page has annotations, but does not state their tab order (/Tabs is not A, S or W).
- `tab-order/not-structure` fails PDF/UA and WCAG: Page has annotations, but its tab order does not follow the structure (/Tabs is not S).

**Fix:** Set `/Tabs` of the page to `/S`, so that the tab key follows the structure.

Clauses: ISO 14289-2:2024, 8.9.3.3; WCAG 2.2, 2.4.3 (A); ISO 14289-1:2014, 7.18.3; Matterhorn 28-008; Matterhorn 28-009

### rich-text

- `rich-text/different` fails PDF/UA: Text with formatting differs from the plain text for it.

**Fix:** Let the text with formatting (`/RC` or `/RV`) say the same as the plain one (`/Contents` or `/V`).

Clauses: ISO 14289-2:2024, 8.9.2.3; ISO 14289-2:2024, 8.10.3.3

## Forms

### widget-tagging

- `widget-tagging/untagged` fails PDF/UA and WCAG: Form field is outside any Form structure element.
- `widget-tagging/wrong-element` fails PDF/UA and WCAG: Form field is outside any Form structure element.

**Fix:** Put the form field into a Form element, with an object reference (`/OBJR`) to it.

Clauses: ISO 14289-1:2014, 7.18.4; Matterhorn 28-010; WCAG 2.2, 1.3.1 (A)

### form-element

- `form-element/no-field` fails PDF/UA: Form element has no form field.
  **Fix:** If people can fill in the field, refer to it from the Form element (`/OBJR`). If the page only shows a filled field, say which kind it is with the attribute `Role` of `PrintField`: `rb`, `cb`, `pb` or `tv`. Delete a Form element that is empty, and tag text that is no field as P.
- `form-element/other-content` fails PDF/UA: Form element holds more than its form field.
  **Fix:** Leave only the field in the Form element, and tag the text beside it, such as its label, as P or Span.
- `form-element/several-widgets` fails PDF/UA: Form element holds more than one form field.
  **Fix:** Give each form field a Form element of its own.

Clauses: ISO 14289-1:2014, 7.18.4; Matterhorn 24-001; ISO 32000-1:2008, 14.8.4.5; ISO 14289-2:2024, 8.10.1

### field-name

- `field-name/missing` fails PDF/UA and WCAG: Form field has no accessible name (/TU or /Alt).

**Fix:** Write what to fill in into the tooltip of the field (`/TU`), such as "Date of birth".

Clauses: ISO 14289-1:2014, 7.18.1; Matterhorn 28-005; WCAG 2.2, 4.1.2 (A)

### field-name-quality

- `field-name-quality/placeholder` is a warning: Name of the form field (/TU) looks like a placeholder.

**Fix:** Replace the tooltip (`/TU`) by one that says what to fill in, such as "Date of birth".

Clauses: WCAG 2.2, 4.1.2 (A)

### field-label

- `field-label/actions` fails PDF/UA: Form field with actions has no description (/Contents).
  **Fix:** Write into `/Contents` of the field what it is for and what its actions do.
- `field-label/missing` fails PDF/UA: Form field has neither a label (Lbl) nor a description (/Contents).
  **Fix:** Put the visible label into a Lbl inside the Form element, or write a description into `/Contents` of the field.

Clauses: ISO 14289-2:2024, 8.10.2.3

### field-outline

- `field-outline/low-contrast` fails WCAG: Form field can only be recognised by a border or background with too little contrast.
- `field-outline/not-checked` was not checked for WCAG: What is painted at a form field could not be read.

**Fix:** Give the field a border or a background that has a contrast of at least 3:1 to what is around it.

Clauses: WCAG 2.2, 1.4.11 (AA)

### change-on-focus

- `change-on-focus/leaves` fails WCAG: Field opens something else or sends the form as soon as it gets the focus.
- `change-on-focus/unexpected` is a warning: Field may take readers to another place as soon as it gets the focus.

**Fix:** Remove the action that runs when the field gets the focus (`/Fo`), and let a button do this.

Clauses: WCAG 2.2, 3.2.1 (A)

### change-on-input

- `change-on-input/unexpected` is a warning: Field may take readers to another place when its value changes.

**Fix:** Let a button do this, or say before the field what will happen.

Clauses: WCAG 2.2, 3.2.2 (A)

### widget-size

- `widget-size/zero` fails PDF/UA: Form field without a size is tagged as content.

**Fix:** Remove the field from the structure tree, or give it a size.

Clauses: ISO 14289-2:2024, 8.9.2.4.13

### xfa-form

- `xfa-form/dynamic` fails PDF/UA: Document is a dynamic XFA form, which PDF/UA forbids.
- `xfa-form/present` fails PDF/UA: Document has an XFA form, which PDF/UA-2 forbids.

**Fix:** Convert the form to a normal PDF form (AcroForm), and remove `/XFA`.

Clauses: ISO 14289-1:2014, 7.15; Matterhorn 25-001; ISO 14289-2:2024, 8.10.1

## Notes and tables of contents

### note-id

- `note-id/missing` fails PDF/UA: Note has no /ID.

**Fix:** Give the Note an `/ID`.

Clauses: ISO 14289-1:2014, 7.9; Matterhorn 19-003

### note-id-unique

- `note-id-unique/duplicate` fails PDF/UA: Two or more notes share the same /ID.

**Fix:** Give each Note an `/ID` of its own.

Clauses: ISO 14289-1:2014, 7.9; Matterhorn 19-004

### note-label

- `note-label/missing` is a warning: Note has no label (Lbl).

**Fix:** Put the number or the sign of the note into a Lbl.

Clauses: Matterhorn 19-001; ISO 32000-1:2008, Table 338

### note-reference

- `note-reference/none` is a warning: No link leads to this note.

**Fix:** Link the number in the text to the note.

Clauses: WCAG 2.2, 2.4.4 (A); Matterhorn 19-002

### note-in-paragraph

- `note-in-paragraph/nested` is a warning: Note is nested inside a paragraph.

**Fix:** Put the Note after the paragraph instead of into it.

Clauses: Matterhorn 09-002

### note-type

- `note-type/old` fails PDF/UA: Note has the type of PDF 1.7: PDF/UA-2 asks for FENote.
  **Fix:** Use FENote instead of Note.
- `note-type/unknown` fails PDF/UA: Note is neither a Footnote nor an Endnote (NoteType).
  **Fix:** Set the attribute `/NoteType` of the FENote to `Footnote` or `Endnote`.

Clauses: ISO 14289-2:2024, 8.2.5.14

### toc-link

- `toc-link/missing` is a warning: Table of contents entry has no link.
  **Fix:** Link the entry to its section. Word, LibreOffice and InDesign do this in tables of contents that they make.
- `toc-link/multiple` is a warning: Table of contents entry has more than one link.
  **Fix:** Use one link for the whole entry.

Clauses: WCAG 2.2, 2.4.5 (AA)

### toc-reference

- `toc-reference/missing` fails PDF/UA: Table of contents entry does not name the element that it stands for (/Ref).

**Fix:** Name the structure element of the section in `/Ref` of the TOCI.

Clauses: ISO 14289-2:2024, 8.2.5.8

### toc-target

- `toc-target/invalid` is a warning: Link of this table of contents entry has no valid target.
- `toc-target/not-a-heading` is a warning: Title that this table of contents entry leads to is not tagged as a heading or caption.
- `toc-target/wrong-heading` is a warning: Table of contents entry does not lead to the matching heading.

**Fix:** Let the entry lead to the heading with the same text, and tag this as H1 to H6. Updating the table of contents in the source document usually does this.

Clauses: WCAG 2.2, 2.4.4 (A)

## Contrast

### text-contrast

- `text-contrast/artifact` is a warning: Text in an artifact has less contrast than text needs.
  **Fix:** Make the text darker or its background lighter, if people should read it.
- `text-contrast/below-aa` fails WCAG: Text contrast is below the WCAG AA minimum.
  **Fix:** Make the text darker or its background lighter. It needs a contrast of 4.5:1, and large text 3:1 (from 18 pt, or 14 pt in bold).
- `text-contrast/below-aaa` is a warning: Text contrast is below the WCAG AAA level.
  **Fix:** Nothing has to change for level AA. Level AAA needs 7:1, and large text 4.5:1.
- `text-contrast/not-checked` was not checked for WCAG: Text contrast could not be checked.
  **Fix:** Check the contrast of this text by eye or with a colour picker. [Contrast](contrast.md) says what is measured.

Clauses: WCAG 2.2, 1.4.3 (AA); WCAG 2.2, 1.4.6 (AAA)

## Fonts and characters

### font-embedding

- `font-embedding/not-embedded` fails PDF/UA: Font program is not embedded in the file.

**Fix:** Embed all fonts when you export the file. If the licence of a font forbids this, use another one.

Clauses: ISO 14289-1:2014, 7.21.4.1; Matterhorn 31-009

### font-glyphs

- `font-glyphs/missing` fails PDF/UA: Text uses a glyph that the embedded font program does not have.
- `font-glyphs/notdef` fails PDF/UA: Text uses the .notdef glyph, which stands for no character.

**Fix:** Use a font that has this character, and export the file again.

Clauses: ISO 14289-1:2014, 7.21.4.1; Matterhorn 31-011; ISO 14289-1:2014, 7.21.8; Matterhorn 31-030

### font-widths

- `font-widths/mismatch` fails PDF/UA: Glyph widths in the font dictionary differ from the embedded font program.

**Fix:** Write the widths of the embedded font program into `/Widths` or `/W`. Exporting the file again usually does this.

Clauses: ISO 14289-1:2014, 7.21.5; Matterhorn 31-016

### font-subset

- `font-subset/charset-extra` fails PDF/UA: /CharSet lists a glyph that the embedded font program does not have.
- `font-subset/charset-incomplete` fails PDF/UA: /CharSet does not list every glyph of the embedded font program.
- `font-subset/cidset-extra` is a warning for PDF/UA: /CIDSet lists a glyph that the embedded font program does not have.
- `font-subset/cidset-incomplete` fails PDF/UA: /CIDSet does not list every glyph of the embedded font program.

**Fix:** Remove the `/CIDSet` or `/CharSet`, or embed the font again with a program that writes it completely.

Clauses: ISO 14289-1:2014, 7.21.4.2; Matterhorn 31-013; ISO 32000-1:2008, 9.8; Matterhorn 31-012; Matterhorn 31-015; Matterhorn 31-014

### font-program

- `font-program/not-checked` was not checked for PDF/UA: Embedded font program cannot be read and was not checked.
- `font-program/other-format` fails PDF/UA: Embedded font program is not of the format that the file says.

**Fix:** Embed the font again. The one in the file is damaged, too large, of an unknown kind, or not of the format that its `/Subtype` says.

Clauses: ISO 14289-1:2014, 7.21.4.1; ISO 32000-1:2008, 9.9

### unicode-mapping

- `unicode-mapping/dingbats` fails PDF/UA: Symbols have no Unicode value that PDF/UA accepts: only the font's own names say what they are.
  **Fix:** Give the font a `/ToUnicode` map that says which characters its symbols are, such as U+2714 for a check mark. If the program that makes the form cannot do that, let it draw the marks as lines.
- `unicode-mapping/invalid` fails PDF/UA and WCAG: Text maps to a Unicode value that stands for no character (U+0000, U+FEFF, or U+FFFE).
  **Fix:** Export the file again with a `/ToUnicode` map for the font, or write the right text into `/ActualText`.
- `unicode-mapping/other-character` is a warning for WCAG: Embedded font has another character for a glyph than /ToUnicode, so the text may be read aloud wrongly.
  **Fix:** Copy the text from the PDF and paste it into a text editor. If other characters appear than on the page, export the file again, or write the right text into `/ActualText`. If the text is right, nothing has to be done.
- `unicode-mapping/other-letters` fails WCAG: Text has letters with the Unicode values of other ones, so it is read aloud and searched wrongly.
  **Fix:** Export the file again with a `/ToUnicode` map for the font, or write the right text into `/ActualText`.
- `unicode-mapping/private-use` is a warning for WCAG: Text has a symbol without a standard meaning (private use area); if it says something, it needs a text.
  **Fix:** Export the file again with a `/ToUnicode` map for the font, or write the right text into `/ActualText`.
- `unicode-mapping/replacement` fails WCAG: Text maps to U+FFFD, which stands for an unknown character, so it cannot be read aloud or searched.
  **Fix:** Export the file again with a `/ToUnicode` map for the font, or write the right text into `/ActualText`.
- `unicode-mapping/unmapped` fails PDF/UA and WCAG: Text uses characters with no Unicode value, so it cannot be read aloud or searched.
  **Fix:** Export the file again with a `/ToUnicode` map for the font, or write the right text into `/ActualText`.

Clauses: ISO 14289-1:2014, 7.21.7; Matterhorn 31-027; ISO 32000-1:2008, 9.10.2; Matterhorn 31-028; Matterhorn 31-029; WCAG 2.2, 1.1.1 (A); Matterhorn 10-001

### private-use

- `private-use/in-content` fails PDF/UA: Content has characters without a standard meaning (private use area), and no text stands for them.
  **Fix:** Write what the symbol means into `/ActualText` or `/Alt`.
- `private-use/in-text` fails PDF/UA: Text for assistive technology has characters without a standard meaning (private use area).
  **Fix:** Replace these characters in `/Alt`, `/ActualText` or the other text by normal ones or by words.

Clauses: ISO 14289-2:2024, 8.4.3; ISO 14289-2:2024, 8.6

### cid-ordering

- `cid-ordering/mismatch` fails PDF/UA: CID font and its CMap name different character collection orderings.

**Fix:** Embed the font with the CMap `Identity-H`, or give both the same `/Ordering`.

Clauses: ISO 14289-1:2014, 7.21.3.1; Matterhorn 31-002

### cid-registry

- `cid-registry/mismatch` fails PDF/UA: CID font and its CMap name different character collection registries.

**Fix:** Embed the font with the CMap `Identity-H`, or give both the same `/Registry`.

Clauses: ISO 14289-1:2014, 7.21.3.1; Matterhorn 31-001

### cid-supplement

- `cid-supplement/too-high` fails PDF/UA: CID font is made for a newer character collection supplement than its CMap.
- `cid-supplement/too-low` fails PDF/UA: CID font supports an older character collection supplement than its CMap needs.

**Fix:** Embed the font with the CMap `Identity-H`, or let the `/Supplement` of both fit.

Clauses: ISO 14289-2:2024, 8.4.5.3.1; ISO 14289-1:2014, 7.21.3.1; Matterhorn 31-003

### cid-to-gid-map

- `cid-to-gid-map/invalid` fails PDF/UA: Embedded TrueType CID font lacks a usable /CIDToGIDMap (a stream or Identity).

**Fix:** Give the font a `/CIDToGIDMap`: the name `Identity` or a stream.

Clauses: ISO 14289-1:2014, 7.21.3.2; Matterhorn 31-004; Matterhorn 31-005

### cmap-embedding

- `cmap-embedding/not-embedded` fails PDF/UA: Font uses a CMap that is neither embedded nor predefined (ISO 32000-1, Table 118).

**Fix:** Embed the CMap, or use a predefined one such as `Identity-H`.

Clauses: ISO 14289-1:2014, 7.21.3.3; Matterhorn 31-006

### cmap-parent

- `cmap-parent/not-predefined` fails PDF/UA: Embedded CMap builds on another CMap that is not predefined (ISO 32000-1, Table 118).

**Fix:** Embed a CMap that builds on no other one (`/UseCMap`), or only on a predefined one.

Clauses: ISO 14289-1:2014, 7.21.3.3; Matterhorn 31-008

### cmap-writing-mode

- `cmap-writing-mode/mismatch` fails PDF/UA: Embedded CMap declares one writing mode in its dictionary and another in its data.

**Fix:** Set `/WMode` in the dictionary of the CMap to the value in its data.

Clauses: ISO 14289-1:2014, 7.21.3.3; Matterhorn 31-007

### symbolic-truetype

- `symbolic-truetype/has-encoding` fails PDF/UA: Symbolic TrueType font must not have an /Encoding entry.

**Fix:** Remove `/Encoding` from the font, or mark it as non-symbolic in `/Flags` if it has normal letters.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-024

### truetype-cmap

- `truetype-cmap/ambiguous` fails PDF/UA: Embedded program of a symbolic TrueType font has several character maps and none is Microsoft Symbol (3,0).
- `truetype-cmap/no-unicode` fails PDF/UA: Encoding has /Differences but the embedded TrueType program has no Microsoft Unicode (3,1) character map.
- `truetype-cmap/none` fails PDF/UA: Embedded program of a TrueType font has no character map that fits its use.

**Fix:** Embed the font again with another program. The character map in the embedded font does not fit the way in which the PDF uses it.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-026; ISO 32000-1:2008, 9.6.6.4; Matterhorn 31-023; Matterhorn 31-017; Matterhorn 31-025

### truetype-encoding

- `truetype-encoding/unsupported` fails PDF/UA: Non-symbolic TrueType font is not based on MacRomanEncoding or WinAnsiEncoding.

**Fix:** Use `WinAnsiEncoding` or `MacRomanEncoding` for the font, or embed it as a composite font with `Identity-H`.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-019; Matterhorn 31-020; Matterhorn 31-021

### truetype-glyph-names

- `truetype-glyph-names/unlisted` fails PDF/UA: TrueType /Differences array uses glyph names outside the Adobe Glyph List.

**Fix:** Use names of the Adobe Glyph List in `/Differences`, or embed the font as a composite font with `Identity-H`.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-022

## Attachments, layers and other files

### embedded-file-name

- `embedded-file-name/blank` fails PDF/UA: Embedded file name in /F or /UF is blank.
- `embedded-file-name/missing` fails PDF/UA: Embedded file lacks a file name in /F or /UF.

**Fix:** Write the name of the attached file into `/F` and `/UF` of its file specification.

Clauses: ISO 14289-1:2014, 7.11; Matterhorn 21-001

### embedded-file-description

- `embedded-file-description/missing` fails PDF/UA: Embedded file has no description (/Desc).

**Fix:** Write what the attached file is into `/Desc` of its file specification.

Clauses: ISO 14289-2:2024, 8.14.1

### file-relationship

- `file-relationship/missing` fails PDF/UA: Attached file does not say what it is for the document (/AFRelationship).

**Fix:** Set `/AFRelationship` of the file specification, for example to `Source`, `Data` or `Supplement`.

Clauses: ISO 14289-2:2024, 8.9.2.4.10

### layer-name

- `layer-name/missing` fails PDF/UA: Layer configuration has no name.

**Fix:** Give each configuration of the layers (`/OCProperties`) a `/Name`.

Clauses: ISO 14289-1:2014, 7.10; Matterhorn 20-001; Matterhorn 20-002

### layer-auto-state

- `layer-auto-state/present` fails PDF/UA: Layer configuration switches layers automatically (/AS entry).

**Fix:** Remove `/AS` from the configurations of the layers (`/OCProperties`).

Clauses: ISO 14289-1:2014, 7.10; Matterhorn 20-003

### reference-xobject

- `reference-xobject/present` fails PDF/UA: Page content is imported from another file (reference XObject).

**Fix:** Copy the content into this file, and remove `/Ref` from the form XObject.

Clauses: ISO 14289-1:2014, 7.20; Matterhorn 30-001

## Damaged files

### file-syntax

- `file-syntax/attribute-value` fails PDF/UA: Attribute has a value that ISO 32000-1 does not know.
- `file-syntax/colour-operands` fails PDF/UA: Colour operator does not have as many operands as its colour space needs.
- `file-syntax/content-stream` fails PDF/UA: Content stream has a syntax error or cannot be decoded.
- `file-syntax/damaged-object` fails PDF/UA: Object is damaged and was read only in part.
- `file-syntax/date` is a warning for PDF/UA: Date does not follow the PDF date format (ISO 32000-1, 7.9.4).
- `file-syntax/layer-settings-missing` fails PDF/UA: Layers without the settings that say which of them are on (/D of /OCProperties) (ISO 32000-1, Table 100).
- `file-syntax/marked-content-missing` fails PDF/UA: Structure element whose marked content is missing (ISO 32000-1, 14.7.4.2).
- `file-syntax/marked-content-repeated` fails PDF/UA: Marked-content identifier is used more than once in the same content (ISO 32000-1, 14.7.4.2).
- `file-syntax/metadata-stream` fails PDF/UA: Metadata stream whose data is no FlateDecode (zlib) data, as its /Filter says (ISO 32000-1, 7.4.4).
- `file-syntax/stream` fails PDF/UA: Stream has a syntax error.
- `file-syntax/stream-length` fails PDF/UA: Stream whose /Length is not the length of its data (ISO 32000-1, 7.3.8.2).
- `file-syntax/structure-kid` fails PDF/UA: Structure element kid that is no marked-content identifier, structure element, marked-content reference or object reference (ISO 32000-1, 14.7.2).
- `file-syntax/structure-loop` fails PDF/UA: Structure element is one of its own descendants.
- `file-syntax/structure-page-missing` fails PDF/UA: Structure element with marked-content kids has no page (Pg) (ISO 32000-1, 14.7.4.2).
- `file-syntax/structure-page-unlisted` fails PDF/UA: Object reference whose page (Pg) is not a page of the document.
- `file-syntax/structure-parents` fails PDF/UA: Structure element is listed as a kid more than once.
- `file-syntax/structure-type` fails PDF/UA: Structure element whose /Type is not StructElem.
- `file-syntax/type-entry` fails PDF/UA: Dictionary whose /Type is no name (ISO 32000-1, 7.3.7).
- `file-syntax/unreadable` fails PDF/UA: Part of the file could not be read.
- `file-syntax/xmp-date` is a warning for PDF/UA: Date does not follow the XMP date format.

**Fix:** Save the file again with another program, or correct the program that writes it. The finding names the clause of ISO 32000 for this place.

Clauses: ISO 14289-1:2014, 6.1; ISO 32000-1:2008

### page-tree

- `page-tree/missing-page` fails PDF/UA: Page cannot be found.
- `page-tree/no-pages` fails PDF/UA: Document has no page that can be found.
- `page-tree/not-checked` was not checked for PDF/UA, WCAG and quality: Pages that cannot be found were not checked.

**Fix:** The file is damaged. Export it again from its source, or repair it with another program.

Clauses: ISO 14289-1:2014, 6.1; ISO 32000-1:2008, 7.7.3

### page-content

- `page-content/not-checked` was not checked for PDF/UA, WCAG and quality: Page content could not be fully checked.

**Fix:** Save the file again with another program. The content of this page is damaged or over one of the [limits](limits.md).

Clauses: ISO 14289-1:2014, 6.1; ISO 32000-1:2008, 7.8
