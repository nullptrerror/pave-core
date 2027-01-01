# Findings and how to fix them

<!-- Written by scripts/findings.mjs. Change docs/findings-fixes.json or docs/findings-why.json instead. -->

All problems that PAVE finds in a PDF, with why each one matters, what to do about it, and the clause of the standard behind it. The heading is the part of the `id` in a report before the slash, so `heading-levels/skipped` is under [heading-levels](#heading-levels).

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

**PDF without a title.** The title is the first thing that a screen reader says about a document, and what a tab or window shows. Without it, people hear a file name, or nothing.

- `document-title/missing` fails PDF/UA and WCAG: Document has no title (dc:title) in its XMP metadata.

**Fix:** Write the title into the document properties, so that the XMP metadata has a `dc:title`.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 06-003; WCAG 2.2, 2.4.2 (A)

### title-display

**The window shows the file name instead of the title.** A title only helps if the program shows it. With several files open, “scan_0412.pdf” does not tell anybody which one is the budget.

- `title-display/off` fails PDF/UA and WCAG: Window shows the file name instead of the document title.

**Fix:** Set `/DisplayDocTitle` in `/ViewerPreferences` to `true`. In Acrobat: Document Properties, Initial View, Show: Document Title.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 07-001; Matterhorn 07-002; WCAG 2.2, 2.4.2 (A)

### title-quality

**Title that may not identify the document.** A screen reader may announce the title first. A file name or a template title makes it hard to tell which document is open.

- `title-quality/looks-generated` is a warning: Document title looks like a file name or path.
- `title-quality/placeholder` is a warning: Document title looks like a default or a template instruction.

**Fix:** Set the title in the document properties to the subject a reader would recognise, such as "Budget 2027". Check the title again after exporting the PDF.

Clauses: Matterhorn 06-004; WCAG 2.2, 2.4.2 (A)

### xmp-metadata

**PDF without XMP metadata.** The metadata holds the title, and the entry that says that a file is PDF/UA. Without it, a program can know neither.

- `xmp-metadata/missing` fails PDF/UA: Document has no XMP metadata.

**Fix:** Export the file with metadata, or add a `/Metadata` stream with XMP to the document catalog.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 06-001

### pdfua-identifier

**The file does not say that it is PDF/UA.** This entry is how a program knows that the author promises an accessible file. It is a promise and no proof, so add it last, when everything else is right.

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

**The PDF version does not fit PDF/UA.** PDF/UA-1 is based on PDF 1.7, and PDF/UA-2 on PDF 2.0. Tags and attributes of the other version may mean nothing to the program that reads them.

- `pdf-version/not-1` fails PDF/UA: File is not PDF 1.0 to 1.7, which PDF/UA-1 requires.
  **Fix:** Save the file as PDF 1.7, or declare PDF/UA-2, which is made for PDF 2.0, and meet its rules.
- `pdf-version/not-2` fails PDF/UA: File is not PDF 2.0, which PDF/UA-2 requires.
  **Fix:** Save the file as PDF 2.0, or declare PDF/UA-1 instead of PDF/UA-2.

Clauses: ISO 14289-1:2014, 6.1; ISO 14289-2:2024, 6.1

### bookmark-destination

**Bookmark with a missing destination.** A reader who chooses a bookmark may stay on the same page or land at the beginning of the document and have to search for the section.

- `bookmark-destination/missing` is a warning: Bookmark points to a missing destination in this document.

**Fix:** Open the bookmark, set its destination to the intended section and test it in the exported PDF. Remove the bookmark if that section no longer exists.

Clauses: ISO 32000-1:2008, 12.3.2; ISO 32000-1:2008, 12.3.3

### bookmarks

**Long PDF without bookmarks.** Bookmarks are a table of contents that is always there. Without them, people who cannot skim the pages have to go through all of them to find a chapter.

- `bookmarks/missing` fails quality: Document has headings and several pages, but no bookmarks.

**Fix:** Make bookmarks from the headings. Word, LibreOffice and InDesign can do this when they export.

Clauses: WCAG 2.2, 2.4.5 (AA)

### encryption-access

**Security settings block screen readers.** Some files forbid that their text is copied, and with it that a screen reader gets it. Then a blind person may hear nothing at all.

- `encryption-access/blocked` fails PDF/UA and WCAG: Security settings keep assistive technology from reading the text.

**Fix:** Allow access for assistive technology in the security settings (bit 10 of `/P`), or remove the security.

Clauses: ISO 14289-1:2014, 7.16; Matterhorn 26-002; WCAG 2.2, 1.3.1 (A)

### time-limit

**The document moves on by itself.** Some people need more time to read, or cannot press a key fast enough. If the page turns by itself, they lose their place.

- `time-limit/page` is a warning: Presentation goes on to the next page by itself (/Dur).
- `time-limit/script` is a warning: Script starts a timer, which may be a time limit or make something flicker.

**Fix:** Let readers go on by themselves: remove `/Dur` from the page or the timer from the script, or let them turn it off.

Clauses: WCAG 2.2, 2.2.1 (A); Matterhorn 03-003; Matterhorn 29-001

### scanned-page

**Scanned page without text.** A scan is a picture. A screen reader finds no words on it, nobody can search it, and enlarged text gets blurred.

- `scanned-page/hidden-text` is a warning: Page shows only an image; check that its hidden text says the same.
  **Fix:** Compare the hidden text with the picture, and correct the mistakes of the text recognition.
- `scanned-page/no-text` is a warning: Page shows only an image and has no text; check what the image shows.
  **Fix:** Recognise the text of the scan (OCR), then correct and tag it. If the page is a picture, tag it as a Figure with an `/Alt`.

Clauses: Matterhorn 08-001; WCAG 2.2, 1.1.1 (A); WCAG 2.2, 1.4.5 (AA)

### off-page-content

**Content outside the visible page.** Nobody sees this text, but a screen reader reads it aloud. It is often left over from a crop or from a template.

- `off-page-content/tagged` is a warning: Tagged content lies outside the visible page.

**Fix:** Remove the content outside the page, or mark it as an artifact.

Clauses: Matterhorn 01-001

## Languages

### document-language

**The language of the document is not valid.** A screen reader takes its voice from this entry. With a code that it does not know, it uses the voice of the computer, and a Spanish text is read with English sounds.

- `document-language/irregular` is a warning for PDF/UA: Document language uses an old "i-" registration that few tools support.
- `document-language/malformed` fails PDF/UA: Document language is not a valid language tag.
- `document-language/private` fails PDF/UA: Document language is a private code that other software cannot interpret.
- `document-language/unknown` fails PDF/UA: Document language is not a registered language code.

**Fix:** Set `/Lang` in the document catalog to a registered language tag, such as `en-US` or `es`.

Clauses: ISO 14289-1:2014, 7.2; ISO 32000-1:2008, 14.9.2

### page-language

**PDF without a language.** A screen reader takes its voice from the language of the document. Without one it guesses, and a Spanish text may be read with English sounds. Braille also depends on it.

- `page-language/irregular` is a warning for WCAG: Document language uses an old "i-" registration that few tools support.
- `page-language/malformed` fails WCAG: Document language is not a valid language tag.
- `page-language/missing` fails WCAG: Document does not declare its language (/Lang).
- `page-language/private` fails WCAG: Document language is a private code that other software cannot interpret.
- `page-language/unknown` fails WCAG: Document language is not a registered language code.

**Fix:** Set `/Lang` in the document catalog to a registered language tag, such as `en-US` or `es`.

Clauses: WCAG 2.2, 3.1.1 (A)

### part-language

**The language of a part is not valid.** A quote in another language needs its own voice. With a code that no program knows, it is read with the sounds of the text around it.

- `part-language/irregular` is a warning for PDF/UA and WCAG: Language of part of the content uses an old "i-" registration that few tools support.
- `part-language/malformed` fails PDF/UA and WCAG: Language of part of the content is not a valid language tag.
- `part-language/private` is a warning for PDF/UA and WCAG: Language of part of the content is a private code that other software cannot interpret.
- `part-language/unknown` fails PDF/UA and WCAG: Language of part of the content is not a registered language code.
- `part-language/zero-byte` fails PDF/UA: Language of part of the content ends with a zero byte, which a language tag may not have.

**Fix:** Correct the `/Lang` of the structure element or of the marked content to a registered language tag, such as `fr`.

Clauses: ISO 14289-1:2014, 7.2; ISO 32000-1:2008, 14.9.2; WCAG 2.2, 3.1.2 (AA)

### text-language

**Text without a language.** A screen reader cannot know which voice to use for this text, so it may read it with the sounds of another language.

- `text-language/undetermined` fails PDF/UA and WCAG: Language of this text is not declared.

**Fix:** Set `/Lang` in the document catalog. For text in another language, set it on the structure element of this text.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-001; WCAG 2.2, 3.1.2 (AA)

### language-words

**Text in another language than the file says.** The words are read with the wrong voice. French with English sounds is not French with an accent: nobody understands it.

- `language-words/other` is a warning: Text is not in its declared language.

**Fix:** If all of the document is in this language, set `/Lang` in the document catalog, in most programs with the language of the document. If it is only a part of the text, mark that part with its language, and the program writes `/Lang` for it. Replace a text such as "Lorem ipsum" with a real one.

Clauses: Matterhorn 11-007; WCAG 2.2, 3.1.1 (A); WCAG 2.2, 3.1.2 (AA)

### language-script

**Text in another script than its language.** A voice for English cannot read Greek or Arabic letters. It leaves them out, or spells them one by one.

- `language-script/other` is a warning: Text is not in the script of its declared language.

**Fix:** Set `/Lang` on the text in the other language, for example with a Span around it.

Clauses: Matterhorn 11-007; WCAG 2.2, 3.1.1 (A); WCAG 2.2, 3.1.2 (AA)

### alt-language

**Alternative text without a language.** The description of a picture is only heard, never seen. In the wrong voice, it is lost.

- `alt-language/undetermined` fails PDF/UA and WCAG: Language of the alternative text is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element with the `/Alt`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-002; WCAG 2.2, 3.1.2 (AA)

### actual-text-language

**Replacement text without a language.** This text is read instead of what the page shows. In the wrong voice, nobody understands it.

- `actual-text-language/undetermined` fails PDF/UA and WCAG: Language of the replacement text (/ActualText) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element with the `/ActualText`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-002; WCAG 2.2, 3.1.2 (AA)

### expansion-language

**Written-out abbreviation without a language.** The long form of an abbreviation is read aloud in its place, so it needs the right voice as well.

- `expansion-language/undetermined` fails PDF/UA and WCAG: Language of the abbreviation expansion (/E) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element with the `/E`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-002; WCAG 2.2, 3.1.2 (AA)

### annotation-language

**Description of an annotation without a language.** The description of a link or a comment is only heard, so it needs the right voice.

- `annotation-language/undetermined` fails PDF/UA and WCAG: Language of the annotation description (/Contents) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element of the annotation.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-004; WCAG 2.2, 3.1.2 (AA)

### field-name-language

**Name of a form field without a language.** The name says what belongs into the field. In the wrong voice, people may fill in the wrong thing.

- `field-name-language/undetermined` fails PDF/UA and WCAG: Language of the form field description (/TU) is not declared.

**Fix:** Set `/Lang` in the document catalog, or on the structure element of the form field.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-005; WCAG 2.2, 3.1.2 (AA)

### bookmark-language

**Bookmarks without a language.** Bookmarks are read aloud one after the other when somebody looks for a chapter, so they need the right voice.

- `bookmark-language/undetermined` fails PDF/UA and WCAG: Language of the bookmark titles is not declared.

**Fix:** Set `/Lang` in the document catalog.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-003; WCAG 2.2, 3.1.2 (AA)

### metadata-language

**Title in the metadata without a language.** The title is read aloud when the file opens, so it needs the right voice.

- `metadata-language/undetermined` fails PDF/UA: Language of the title, description, or rights text in the metadata is not declared.

**Fix:** Set `/Lang` in the document catalog, or give these texts in the XMP metadata an `xml:lang`.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 11-006

## Tags and structure

### structure-tree

**PDF without tags.** Tags say what is a heading, a list or a table, and in which order the text is read. Without them, a screen reader guesses from the positions on the page, and mixes up columns and tables.

- `structure-tree/missing` fails PDF/UA and WCAG: Document has no structure tree (/StructTreeRoot).
  **Fix:** Export the file with tags. In Word: Options, "Document structure tags for accessibility". In LibreOffice: "Universal Accessibility (PDF/UA)". In InDesign: "Create Tagged PDF". A finished file can be tagged by hand, for example in Acrobat.
- `structure-tree/not-checked` was not checked for PDF/UA, WCAG and quality: Structure elements nested too deeply could not be checked.
  **Fix:** Nest the structure elements less deeply. [Limits](limits.md) says how deep they can be.

Clauses: ISO 14289-1:2014, 7.1; ISO 32000-1:2008, 14.7.2; WCAG 2.2, 1.3.1 (A)

### tagged-flag

**The file does not say that it is tagged.** Programs look for this entry first. If it is missing, they may ignore the tags, even if there are some.

- `tagged-flag/off` fails PDF/UA and WCAG: Document does not declare itself as tagged.

**Fix:** Set `/Marked` in `/MarkInfo` of the document catalog to `true`, if the file has tags.

Clauses: ISO 14289-1:2014, 6.2; WCAG 2.2, 1.3.1 (A)

### tag-suspects

**The file says that its tags may be wrong.** A program made the tags and was not sure about them. Nobody has confirmed them since, so the order and the headings may be wrong.

- `tag-suspects/present` fails PDF/UA: Document says its own tagging may be wrong (/Suspects true).

**Fix:** Check the tags, then set `/Suspects` in `/MarkInfo` to `false`.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-007

### document-element

**The tags have no Document element at the top.** One element holds all others, so that a program knows where the document starts and ends, and which rules its tags follow.

- `document-element/missing` fails PDF/UA: Structure tree does not have one Document element at its top.
- `document-element/namespace` fails PDF/UA: Document element at the top is not of the PDF 2.0 namespace.

**Fix:** Put one Document element at the top of the structure tree, with all others in it. For PDF/UA-2 it needs the namespace of PDF 2.0.

Clauses: ISO 14289-2:2024, 8.2.5.2

### content-tagging

**Content without a tag.** Everything on a page is either content with a tag, or a decoration that is marked as an artifact. With neither, a screen reader may leave it out, or read it at the wrong place.

- `content-tagging/untagged-image` fails PDF/UA and WCAG: Image is neither tagged nor marked as an artifact.
- `content-tagging/untagged-path` fails PDF/UA and WCAG: Line art is neither tagged nor marked as an artifact.
- `content-tagging/untagged-shading` fails PDF/UA and WCAG: Colour gradient is neither tagged nor marked as an artifact.
- `content-tagging/untagged-text` fails PDF/UA and WCAG: Text is neither tagged nor marked as an artifact.

**Fix:** Tag the content if it tells readers something, for example as P or Figure. Otherwise mark it as an artifact.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-005; WCAG 2.2, 1.3.1 (A)

### content-placement

**Content directly in a grouping element.** Text belongs into a paragraph, a heading or a cell. Directly in a section, nobody can go to it, and it may run into the text around it.

- `content-placement/not-allowed` fails PDF/UA: Content sits directly in an element that may only hold other elements.
- `content-placement/questionable` is a warning for PDF/UA: Content sits directly in a grouping element instead of a paragraph or similar.

**Fix:** Put the content into a P or another element for content, inside the grouping element.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 09-002; ISO 32000-1:2008, 14.8.4

### artifact-nesting

**Artifact inside of tagged content.** An artifact is left out by a screen reader. Inside of content that is read, programs do not agree on what to do with it.

- `artifact-nesting/inside-tagged` fails PDF/UA: Artifact sits inside tagged content.

**Fix:** End the tagged content before the artifact starts, and start it again after it.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-003

### tagged-nesting

**Tagged content inside of an artifact.** What is inside of an artifact is left out, so nobody may hear this content, although it has a tag.

- `tagged-nesting/inside-artifact` fails PDF/UA: Tagged content sits inside an artifact.

**Fix:** Take the tagged content out of the artifact, or make all of it an artifact.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-004

### artifact-text

**Text of the page is marked as decoration.** Everybody sees this text, but a screen reader skips it. People do not even notice that something is missing.

- `artifact-text/header-title` is a warning: Check whether the title-sized text marked as an artifact in the top margin belongs in the reading order.
  **Fix:** If readers need the text, tag it, for example as P. If it only decorates or repeats something, leave it.
- `artifact-text/in-body` is a warning: Body text is marked as an artifact, so assistive technology skips it.
  **Fix:** If readers need the text, tag it, for example as P. If it only decorates or repeats something, leave it.
- `artifact-text/only-sentence` is a warning: Check whether the sentence marked as an artifact belongs in the reading order.
  **Fix:** On a one-page notice, check the highlighted sentence below the larger title. If it gives readers information such as opening hours or instructions, tag it as a paragraph (`P`). Leave a purely decorative line marked as an artifact.

Clauses: Matterhorn 01-002; WCAG 2.2, 1.3.1 (A)

### running-header

**Page header or footer is read on each page.** The same line interrupts the text at the end of each page, often in the middle of a sentence.

- `running-header/line-numbers` is a warning for PDF/UA: Line numbers in the margin are tagged as content; margin line numbers must be artifacts.
- `running-header/page-number` is a warning for PDF/UA: Page number in the margin is tagged as content; a running header, footer or page number must be an artifact.
- `running-header/tagged` is a warning for PDF/UA: Text in the margin is the same on several pages but is tagged as content; a running header or footer must be an artifact.

**Fix:** Mark headers, footers and page numbers as artifacts.

Clauses: ISO 14289-1:2014, 7.8; Matterhorn 18-001

### pagination-subtype

**A possible header or footer has no subtype.** The text is already marked as an artifact. Without a subtype, software that shows page headers and footers has to guess which one it is.

- `pagination-subtype/missing` is a warning: Check whether this repeated pagination artifact needs a header or footer subtype.

**Fix:** Check the highlighted text. If it is a running header or footer, keep it as an artifact with `/Type /Pagination` and add `/Subtype /Header` or `/Subtype /Footer` to its property list. Leave other decorations alone.

Clauses: ISO 14289-1:2014, 7.8; Matterhorn 18-002

### blank-element

**Empty tags for the space between lines.** Pressing Enter to make space leaves empty paragraphs. Some screen readers say “blank” for each one, and an empty line can cut a list in two.

- `blank-element/whitespace` is a warning: Structure element holds nothing but whitespace.

**Fix:** Delete the empty element. In the source document, use spacing instead of empty paragraphs.

Clauses: Matterhorn 01-006

### decorative-text

**Decorative line of repeated characters is read aloud.** Lines built from repeated underscores, dashes or dots look like a rule or a blank to write on, but a screen reader reads every character one by one.

- `decorative-text/fill-in` is a warning: Fill-in blank of repeated underscores is tagged as content.
- `decorative-text/leaders` is a warning: Row of repeated dots (leader) is tagged as content.
- `decorative-text/rule` is a warning: Decorative line of repeated characters is tagged as content.

**Fix:** Mark repeated rule, fill-in or leader characters as an artifact, or replace them with drawn lines, interactive form fields or blank `/ActualText`.

Clauses: Matterhorn 01-006; WCAG 2.2, 1.1.1 (A)

### nesting

**Tag in the wrong place.** The place of a tag has a meaning: an item belongs into a list, and a cell into a row. In another place, a screen reader does not announce it as one.

- `nesting-…/at-root` is a warning for PDF/UA: Element is not inside any other structure element.
- `nesting-…/not-allowed` fails PDF/UA and WCAG: Element is not allowed inside its parent element.
- `nesting-…/not-root` is a warning for PDF/UA: Document element is nested inside another structure element.
- `nesting-…/unusual` is a warning for PDF/UA: Element is unusual inside its parent element.

**Fix:** Move the element to a parent that may hold it, or give it another type. For example, LI belongs into L, TR into Table or TBody, and TD into TR.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 09-002; ISO 32000-1:2008, 14.8.4; Matterhorn 09-005; Matterhorn 09-004; Matterhorn 09-006; ISO/TS 32005:2023; WCAG 2.2, 1.3.1 (A); Matterhorn 09-007; Matterhorn 09-008

### role-map-custom

**Tag that no program knows.** Programs may use tags with their own names if the file says which standard tag each stands for. Without this, a heading named “Title_blue” is no heading for anybody.

- `role-map-custom/unmapped` fails PDF/UA and WCAG: Custom structure type is not mapped to a standard type.

**Fix:** Map the type to a standard one in `/RoleMap`, for example `/Intro` to `/P`, or use a standard type for the element.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 02-001; WCAG 2.2, 1.3.1 (A); ISO 14289-2:2024, 8.2.4

### role-map-cycle

**The role map goes in a circle.** The file says that a tag stands for itself, or for another one that leads back to it. So no program can find out what it means.

- `role-map-cycle/circular` fails PDF/UA and WCAG: Role map sends a structure type back to itself.

**Fix:** Correct `/RoleMap`, so that each type leads to a standard one and none leads back to itself.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 02-003; WCAG 2.2, 1.3.1 (A)

### role-map-standard

**Standard tag with another meaning.** The file says that a tag such as Table stands for something else. The meaning that its author gave to the content is lost.

- `role-map-standard/remapped` fails PDF/UA: Role map changes the meaning of a standard type.

**Fix:** Remove the entry from `/RoleMap`. Standard types keep their meaning.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 02-004

### role-map-meaning

**Heading style that ends up as a paragraph.** The author used a heading style, but the file maps it to a paragraph. It looks like a heading, and no screen reader says so.

- `role-map-meaning/caption` is a warning for PDF/UA and WCAG: Type with the name of a caption is mapped to a paragraph.
  **Fix:** Map the type to `/Caption` in `/RoleMap`, and put it next to or into the Figure or the Table that it belongs to.
- `role-map-meaning/heading` is a warning for PDF/UA and WCAG: Type with the name of a heading is mapped to a paragraph.
  **Fix:** Map the type to its level in `/RoleMap`, for example `/Heading#201` to `/H1`. In InDesign: Paragraph Style Options, Export Tagging, PDF. If the text is no heading, use another style for it.

Clauses: ISO 14289-1:2014, 7.3; Matterhorn 02-002; Matterhorn 13-003; WCAG 2.2, 1.3.1 (A); ISO 14289-1:2014, 7.1

### role-map-namespace

**Tag that is mapped inside of its own namespace.** In PDF 2.0, a mapping leads from one set of tags to another. Inside of the same set it has no meaning, so a program may ignore it.

- `role-map-namespace/same` fails PDF/UA: Structure type is mapped to another type of its own namespace.

**Fix:** Map the type to one of another namespace in `/RoleMapNS`.

Clauses: ISO 14289-2:2024, 8.2.4

### article-thread

**Article thread in another order than the tags.** Some programs follow the thread of an article and others the tags. If they differ, one of the two reads the text in the wrong order.

- `article-thread/other-order` is a warning for PDF/UA: Thread of an article has another order than the tags; a person has to check which one is right.

**Fix:** Look at the order of the thread and of the tags, and correct the one that a person would not follow.

Clauses: ISO 14289-1:2014, 7.12; Matterhorn 22-001

### reading-order

**Text that is read in the wrong order.** The page looks right, because the eye finds the columns. A screen reader follows the tags, and jumps from the middle of one sentence into another.

- `reading-order/across-columns` is a warning for PDF/UA and WCAG: Lines go on after a gap like the one between two columns or in a table; a person has to check the reading order.
  **Fix:** If the page has columns there, tag the whole first column before the second one. If it is a table, tag it as one, with TR, TH and TD.
- `reading-order/fields-before-labels` is a warning for PDF/UA and WCAG: Form fields are read before their labels; a person has to check the reading order.
  **Fix:** Tag each label directly before the Form element of its field so screen readers announce the question before the input.
- `reading-order/fields-upwards` is a warning for PDF/UA and WCAG: Form fields in a column are read from the bottom to the top; a person has to check the reading order.
  **Fix:** Order the Form elements in the column from top to bottom so screen readers and the Tab key move down the form.
- `reading-order/figure-section` is a warning for PDF/UA and WCAG: Figure is read after a later section heading instead of where it appears on the page.
  **Fix:** Move the Figure tag to the section where it visually appears so screen readers announce it before the next section heading.
- `reading-order/in-paragraph` is a warning for PDF/UA and WCAG: Text of a paragraph is read after text that it is above or in front of; a person has to check the reading order.
  **Fix:** Look at the order of the tags, and put them into the order in which a person would read the page.
- `reading-order/labels-before-values` is a warning for PDF/UA and WCAG: Field labels are all read before their values; a person has to check the reading order.
  **Fix:** Interleave each field label directly before its own value so screen readers announce every label with the value it describes.
- `reading-order/line-interrupted` is a warning for PDF/UA and WCAG: Text in a side box is read in the middle of a single line; a person has to check the reading order.
  **Fix:** Move the side box tags before or after the line they interrupt so screen readers read the full line without jumping into the margin.
- `reading-order/list-items` is a warning for PDF/UA and WCAG: List items in a column are read out of top-to-bottom order; a person has to check the reading order.
  **Fix:** Order the LI elements in each list column from top to bottom so screen readers read every item in visual order.
- `reading-order/paired-columns` is a warning for PDF/UA and WCAG: Labels on the left are read after the column of items to their right; a person has to check the reading order.
  **Fix:** Interleave each left-hand label directly before its matching item to the right so screen readers announce every label with the item it introduces.
- `reading-order/row-blocks` is a warning for PDF/UA and WCAG: Blocks in a horizontal row are read out of left-to-right order; a person has to check the reading order.
  **Fix:** Order side-by-side blocks in each horizontal row from left to right (or right to left in right-to-left scripts) so screen readers follow the visual row.
- `reading-order/sidebar` is a warning: Text in the margin is read between later paragraphs.
  **Fix:** Check which paragraph the sidebar explains. Put its tag just before or after that paragraph if the text belongs there.
- `reading-order/table-cells` is a warning for PDF/UA and WCAG: Cells in a table row are read out of left-to-right order; a person has to check the reading order.
  **Fix:** Order the TH and TD elements in each table row from left to right (or right to left in right-to-left scripts) so screen readers follow the visual columns.
- `reading-order/upwards` is a warning for PDF/UA and WCAG: The tags of a page mostly lead from the bottom to the top; a person has to check the reading order.
  **Fix:** Look at the order of the tags, and put them into the order in which a person would read the page.

Clauses: ISO 14289-1:2014, 7.2; Matterhorn 09-001; WCAG 2.2, 1.3.2 (A)

### struct-parent

**Tag that names no parent, or the wrong one.** Programs go up and down the tree of tags. With a wrong link they lose the table or list that an element belongs to.

- `struct-parent/mismatch` fails PDF/UA: Structure element names a parent (/P) that does not list it as a kid.
- `struct-parent/missing` fails PDF/UA: Structure element does not name its parent (/P).

**Fix:** Set `/P` of the structure element to the element that has it as a kid. Programs usually write this right when they save the file again.

Clauses: ISO 14289-1:2014, 7.1; ISO 32000-1:2008, Table 323

### parent-tree

**The way from the page to the tags is broken.** With this table, a program finds the tag of what somebody clicks on or reads. Without it, a screen reader may treat the page as if it had no tags.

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

**Tagged content that is painted more than once.** One tag then stands for several places, so a program does not know which one it is about.

- `reused-form/tagged-content` fails PDF/UA: Form with tagged content is painted more than once.

**Fix:** Paint the content on each page itself, or do not tag it inside a form XObject that is used more than once.

Clauses: ISO 14289-1:2014, 7.20; Matterhorn 30-002; ISO 32000-1:2008, 14.7.4.2

### structure-destination

**Link or bookmark that leads to a place, not to an element.** PDF 2.0 can link to a heading itself. A link to a place on a page moves the view, but a screen reader may go on reading somewhere else.

- `structure-destination/at-opening` fails PDF/UA: Document opens at a place on a page, not at a structure element.
- `structure-destination/of-bookmark` fails PDF/UA: Bookmark leads to a place on a page, not to a structure element.
- `structure-destination/of-link` fails PDF/UA: Link leads to a place on a page, not to a structure element.

**Fix:** Let the link, the bookmark or the opening action name a structure element: `/SD` of the action, or a structure destination.

Clauses: ISO 14289-2:2024, 8.8

## Headings and paragraphs

### headings

**PDF without headings.** People who see skim the headings to find what they need. Screen readers do the same with a key, but only if the headings have tags.

- `headings/none` is a warning: Document has no headings.

**Fix:** Use the heading styles of your program for titles and sections, then export the file with tags. If the report has `heading-text` findings, they show the lines that look like headings.

Clauses: Matterhorn 14-001; WCAG 2.2, 2.4.6 (AA)

### heading-text

**Heading that is tagged as something else.** Large or bold letters say “heading” to the eye only. Without the tag, nobody can jump to it, and with the tag on normal text, the list of headings gets useless.

- `heading-text/in-list` is a warning: List item looks like a heading but is not tagged as one.
  **Fix:** Tag the item as a heading, H1 to H6, without L, LI and LBody. Its number belongs to the text. In the source document, use a heading style with numbers instead of a numbered list.
- `heading-text/in-paragraph` is a warning: Paragraph looks like a heading but is not tagged as one.
  **Fix:** Tag the paragraph as a heading, H1 to H6. In the source document, use a heading style instead of bold text.
- `heading-text/in-text` is a warning: Heading is in one element with other text.
  **Fix:** Put the heading into an element of its own, H1 to H6, before the P with the text. In the source document, use a heading style, and end the heading with Enter and not with a line break (Shift+Enter).
- `heading-text/paragraph` is a warning: Heading holds a whole paragraph of text.
  **Fix:** Tag the text as P. Only the title of a section is a heading.
- `heading-text/split` is a warning: Heading goes on in a separate heading element.
  **Fix:** Put the whole heading into one element.
- `heading-text/title-level` is a warning: Title has the same heading level as the parts of the document.
  **Fix:** Keep H1 for the title, and move each other heading one level down: H1 to H2, H2 to H3. In a document for PDF/UA-2, you can also tag the title as Title and leave the headings as they are.

Clauses: Matterhorn 01-006; WCAG 2.2, 1.3.1 (A); WCAG 2.2, 2.4.6 (AA)

### heading-start

**The first heading is not on level 1.** The level says how the parts belong together. A document that starts on level 3 sounds as if something is missing before it.

- `heading-start/empty` is a warning: Document's only heading elements are empty.
  **Fix:** Remove the empty heading element and tag the document's real titles and section headings as H1 to H6.
- `heading-start/not-h1` fails PDF/UA: Document does not start with a level 1 heading.
  **Fix:** Make the first heading an H1.

Clauses: ISO 14289-1:2014, 7.4.2; Matterhorn 14-002; WCAG 2.2, 1.3.1 (A)

### heading-levels

**Heading level that is left out.** After level 2 comes level 4: did somebody miss a heading, or is there none? People who cannot see the page have no way to tell.

- `heading-levels/skipped` fails or is a warning for PDF/UA and quality: Heading is more than one level below the heading before it.

**Fix:** Do not leave out a level: H2 comes after H1, and H3 after H2. Choose the level by the meaning of the heading, not by its size.

Clauses: ISO 14289-1:2014, 7.4.2; Matterhorn 14-003; WCAG 2.2, 1.3.1 (A)

### heading-style

**Two kinds of heading tags in one document.** H gets its level from the sections around it, and H1 to H6 have it in their name. With both, programs work out different levels.

- `heading-style/mixed` fails PDF/UA: Document mixes unnumbered (H) and numbered (H1, H2, ...) headings.

**Fix:** Use only H1 to H6 in the whole document, and no H.

Clauses: ISO 14289-1:2014, 7.4.4; Matterhorn 14-007

### heading-per-section

**Several headings in one section.** The tag H takes its level from its section, so it can only be there once. A second one looks like the title of the same part.

- `heading-per-section/repeated` fails PDF/UA: Section has more than one unnumbered heading (H).

**Fix:** Give each H a Sect of its own, or use H1 to H6.

Clauses: ISO 14289-1:2014, 7.4.4; Matterhorn 14-006

### heading-type

**Heading without a level.** A program has to work out the level of the tag H from the sections around it. PDF/UA-2 only allows headings that say their level themselves.

- `heading-type/unnumbered` fails PDF/UA: Heading has no level: PDF/UA-2 allows H1, H2 and so on, but not H.

**Fix:** Use H1 to H6 instead of H.

Clauses: ISO 14289-2:2024, 8.2.5.12

### paragraph-text

**Paragraphs that are tagged as one, or cut in two.** Screen readers go from paragraph to paragraph. A page that is one paragraph can only be read as a whole, and a sentence that is cut in two sounds finished in the middle.

- `paragraph-text/several` is a warning: One element holds more than one paragraph.
  **Fix:** Give each paragraph a P of its own. In the source document, end a paragraph with the Enter key, not with line breaks.
- `paragraph-text/split` is a warning: Sentence goes on in the next paragraph element.
  **Fix:** Put the whole sentence into one P, also if it goes on in the next column or on the next page.

Clauses: Matterhorn 01-006; WCAG 2.2, 1.3.1 (A)

### drawn-text

**Text that is only drawn.** A screen reader can skip letters drawn as shapes. If a word is tagged as a figure, the reader may announce a graphic in the middle of a sentence.

- `drawn-text/inline-figure` is a warning: A figure in a sentence may be a word drawn as outlines.
  **Fix:** Check whether the highlighted drawing is a word in the sentence. Use real text for the word, or tag the outlines as a Span with the word in `/ActualText`. Keep meaningful icons and logos as figures.
- `drawn-text/no-alternative` is a warning: Heading or paragraph consists of shapes and has no text.
  **Fix:** Use real text with a font instead of outlines, or write the text into `/ActualText`.

Clauses: Matterhorn 13-008; WCAG 2.2, 1.4.5 (AA); Matterhorn 13-001; WCAG 2.2, 1.1.1 (A)

### text-alt

**Alternative text on normal text.** The alternative is read instead of the text. If it is shorter, or older than the text, people hear something else than the page says.

- `text-alt/present` is a warning: Text element has alternative text, which can hide the text itself from assistive technology.

**Fix:** Remove the `/Alt` from the text element. Assistive technology can read it instead of the text itself.

Clauses: WCAG 2.2, 1.1.1 (A)

### actual-text

**Replacement text that hides or breaks content.** When `/ActualText` is blank or contains characters with no standard Unicode meaning, a screen reader says nothing or reads an unreadable symbol instead of what the page shows.

- `actual-text/blank` is a warning: The replacement text (/ActualText) of words is blank, so nobody hears them.
  **Fix:** Remove the `/ActualText`, or write what the words say. If they are only a decoration, tag them as an artifact.
- `actual-text/encoding` is a warning for WCAG: Alternative or replacement text uses Windows-1252 bytes in a PDFDocEncoding string, producing wrong characters.
  **Fix:** Remove the `/ActualText`, or write what the words say. If they are only a decoration, tag them as an artifact.
- `actual-text/private-use` is a warning for WCAG: Replacement text (/ActualText) uses a symbol without a standard meaning (private use area); if it says something, replace it with standard text.
  **Fix:** Replace private use characters in `/ActualText` with standard Unicode characters (such as `•` for a bullet) or words, or tag a decorative list marker as an artifact or `Lbl`.
- `actual-text/replacement` fails WCAG: Replacement text (/ActualText) contains U+FFFD, which stands for an unknown character.
  **Fix:** Replace `U+FFFD` in `/ActualText` with the intended standard Unicode text.

Clauses: WCAG 2.2, 1.3.1 (A); WCAG 2.2, 1.1.1 (A)

### spaced-text

**Words broken into single letters.** Inserting spaces or line breaks between every letter for visual layout makes a screen reader spell the words out letter by letter instead of reading them.

- `spaced-text/letters` is a warning: Words are broken into single letters separated by spaces or line breaks, so screen readers spell them out.

**Fix:** Write the words without inserting spaces or line breaks between individual letters (use character spacing or rotated text for visual layout), or supply the full wording in `/ActualText`.

Clauses: ISO 32000-1:2008, 14.9.4; WCAG 2.2, 1.3.2 (A)

### struck-text

**Struck-out text without semantic markup.** A line drawn through text visually shows deletion, but a screen reader reads the struck-out words as normal text unless replacement text says what was removed.

- `struck-text/unmarked` is a warning: Text is visually struck out without replacement text or semantic markup.

**Fix:** Supply `/ActualText` or `/Alt` stating that the text is deleted (for example, "deleted: ..."), remove the struck-out text if it is no longer needed, or mark decorative strike lines and removed text appropriately.

Clauses: ISO 32000-1:2008, 14.9.4; WCAG 2.2, 1.3.1 (A)

## Lists

### list-tagging

**List missing or split across tags.** A screen reader uses list tags to announce how many items follow and to move between them. A reader jumping to the next item can miss a paragraph tagged outside the list.

- `list-tagging/continuation` is a warning: Paragraph may belong to the preceding list item.
  **Fix:** Check whether the highlighted paragraph continues the item above it. If it does, put both paragraphs in that item’s LBody and keep the items together in one L. Leave independent text outside the list.
- `list-tagging/flattened-sublist` is a warning: Indented sub-list items are tagged as siblings of the outer list instead of a nested list.
  **Fix:** Move the indented sub-list items into a nested L element inside their parent item's LI and LBody elements instead of tagging them as direct siblings in the outer list.
- `list-tagging/in-paragraph` is a warning: Paragraph contains a bulleted list that is not tagged as one.
  **Fix:** Split the bulleted lines into a proper L list with one LI, Lbl, and LBody per item instead of keeping them inside one paragraph.
- `list-tagging/nested-list` is a warning: List is nested directly inside another list without a parent list item.
  **Fix:** Remove redundant wrapper L elements that contain no list items, or place each nested L inside its parent item's LI and LBody elements instead of directly inside an outer L before any LI.
- `list-tagging/paragraphs` is a warning: Paragraphs look like a list but are not tagged as one.
  **Fix:** Use the list function of your program, so that the items become L, LI, Lbl and LBody.
- `list-tagging/split` is a warning: List goes on in a separate list element.
  **Fix:** Put all items into one L.
- `list-tagging/table-split` is a warning: Consecutive table rows wrap sequential numbering in separate single-item lists.
  **Fix:** Replace single-item L lists inside consecutive table rows with plain cell paragraphs (P) inside TH or TD so screen readers do not announce a new one-item list on every row.

Clauses: ISO 14289-1:2014, 7.6; Matterhorn 16-003; WCAG 2.2, 1.3.1 (A)

### list-body

**List item without a body.** The body of an item holds its text. Without it, or with two, programs do not agree on what belongs to the item.

- `list-body/not-one` fails quality: List item does not have exactly one body (LBody).

**Fix:** Give each LI exactly one LBody, which has the content of the item.

Clauses: Matterhorn 09-005; ISO 32000-1:2008, Table 336

### list-label

**Bullet or number without its own tag.** The label of an item has its own tag, so that a program can read it, count it or leave it out.

- `list-label/in-body` is a warning: Labels of the list items are not tagged as Lbl.

**Fix:** Put the number or the bullet into a Lbl in front of the LBody.

Clauses: Matterhorn 01-006; ISO 32000-1:2008, Table 336; WCAG 2.2, 1.3.1 (A)

### list-numbering

**List that does not say how it is numbered.** The numbers of a list have a meaning if the text says “see point 4”. This entry tells a program that they are numbers, and of which kind, so that it does not leave them out.

- `list-numbering/missing` fails PDF/UA: Numbered list has no ListNumbering attribute.
- `list-numbering/not-stated` fails PDF/UA: List has labels, but does not state their kind (ListNumbering).
- `list-numbering/other-bullet` is a warning for PDF/UA: List with bullets states another style than its labels have.
- `list-numbering/other-style` is a warning for PDF/UA: Numbered list states another style than its labels have.
- `list-numbering/unnumbered` fails PDF/UA: Numbered list does not state that it is numbered.

**Fix:** Set the attribute `/ListNumbering` of the L to the kind of its labels, such as `Decimal`, `UpperRoman` or `Disc`.

Clauses: ISO 14289-1:2014, 7.6; Matterhorn 16-001; Matterhorn 16-002; ISO 32000-1:2008, Table 347; ISO 14289-2:2024, 8.2.5.25

## Tables

### header-cells

**Header cells without the cells that they belong to.** In a table, a screen reader reads the header with each cell: “March, 412”. It can only do that if the header says whether it is for its row or its column.

- `header-cells/contradictory-scope` is a warning for PDF/UA and WCAG: Header cell says that it applies to a row or column without data cells (/Scope).
  **Fix:** Set `/Scope` to the direction in which the data cells of this header are: `Column` or `Row`.
- `header-cells/group-row` is a warning: Spanning group header row is tagged as TD instead of TH.
  **Fix:** Tag spanning group subheader rows as TH (with `/Scope` or `/ID` and `/Headers` on their data cells) instead of TD so screen readers announce which group each row belongs to.
- `header-cells/no-scope` fails PDF/UA: Header cell does not say which cells it applies to (/Scope).
  **Fix:** Give the TH a `/Scope`: `Column`, `Row` or `Both`. For complicated tables, name the header cells in `/Headers` of the data cells.
- `header-cells/not-checked` was not checked for PDF/UA and WCAG: Table has too many columns to check which cells its header cells apply to.
  **Fix:** Give each TH a `/Scope`.
- `header-cells/outside-table` is a warning: Column headers appear to be tagged outside the table above blank TH cells.
  **Fix:** Move the column header paragraphs above the table into the corresponding TH cells of the table's header row so screen readers announce column headers with each data cell.
- `header-cells/row-column` is a warning: Row header column is tagged as TD instead of TH.
  **Fix:** Tag the row header cells in the label column as TH with `/Scope` `Row` instead of TD so screen readers announce each row label with its value.
- `header-cells/unassociated` fails PDF/UA and WCAG: Header cell does not apply to any data cell.
  **Fix:** Correct the `/Scope` of the header cell. If it is no header, tag it as TD.
- `header-cells/unknown` fails PDF/UA and WCAG: Data cell names a header cell that its table does not have (/Headers).
  **Fix:** Correct the `/Headers` of the data cell. They name an `/ID` that no TH of this table has.

Clauses: ISO 14289-1:2014, 7.5; Matterhorn 15-005; WCAG 2.2, 1.3.1 (A); Matterhorn 15-003

### table-cells

**Table without header cells.** Without headers, a table is a row of numbers. The eye finds the top of the column, but somebody who hears “412” does not know of what.

- `table-cells/missing` is a warning: Table has no header cells or no data cells.
  **Fix:** Tag header cells as TH and the others as TD. If the table only arranges things on the page, do not tag it as a table.
- `table-cells/one-line` is a warning: Table has only one row or column and no header cells; a person has to check that it is a table.
  **Fix:** If it is only a box around a text, or things beside each other, do not tag it as a table. Tag what is in it, for example as P. If it is a table, tag its header cells as TH.

Clauses: Matterhorn 15-001; WCAG 2.2, 1.3.1 (A); Matterhorn 15-004

### table-shape

**Table with rows of different lengths.** If a cell is missing, all cells after it move by one. A screen reader then reads the header of the wrong column with them.

- `table-shape/irregular-row` fails or is a warning for PDF/UA and WCAG: Table row spans a different number of columns than the rest of the table.
  **Fix:** Give each row the same number of columns. Cells over several columns or rows need `/ColSpan` or `/RowSpan`.
- `table-shape/missing-row-span` is a warning: Table cell visually spans multiple rows but does not declare /RowSpan.
  **Fix:** Give each row the same number of columns. Cells over several columns or rows need `/ColSpan` or `/RowSpan`.
- `table-shape/split-rows` is a warning: Wrapped lines of table cells appear to be tagged as separate table rows.
  **Fix:** Merge the wrapped continuation lines into the table cells of the row above so each logical entry is one TR instead of multiple rows.

Clauses: ISO 14289-1:2014, 7.5; WCAG 2.2, 1.3.1 (A); ISO 14289-2:2024, 8.2.5.26

### table-tagging

**Table without its tags.** With the tags, a screen reader says the row and the column of each number, and people can go up and down in the table. Without them, they hear only one number after the other.

- `table-tagging/in-figure` is a warning: Table is tagged as a Figure.
  **Fix:** Tag the table as Table with TR, TH and TD instead of wrapping it in a Figure.
- `table-tagging/paragraphs` is a warning: Table is not tagged as one.
  **Fix:** Make the table with the table function of your program, not with tabs or blanks. In the PDF, tag it as Table with TR, TH and TD.

Clauses: ISO 14289-1:2014, 7.5; Matterhorn 01-006; WCAG 2.2, 1.3.1 (A)

## Figures, formulas and media

### figure-alt

**Picture without alternative text.** A screen reader can only say “graphic”. Whatever the picture shows, a chart, a map or a warning, is lost for people who do not see it.

- `figure-alt/blank-replacement` fails WCAG: Replacement text (/ActualText) of figure is blank.
  **Fix:** Write the text of the picture into `/ActualText`. If it has none, remove this entry and write an `/Alt`.
- `figure-alt/missing` fails PDF/UA and WCAG: Figure has no alternative text.
  **Fix:** Write an `/Alt` that says what the figure tells readers. If it only decorates the page, mark it as an artifact.

Clauses: ISO 14289-1:2014, 7.3; Matterhorn 13-004; WCAG 2.2, 1.1.1 (A)

### alt-quality

**Alternative text that says nothing.** “IMG_2041.jpg” or “image” is read aloud, but tells nobody what the picture shows. For a check by a program it looks solved, so it is rarely noticed.

- `alt-quality/looks-generated` is a warning: Alternative text looks like a file name or path.
- `alt-quality/placeholder` is a warning: Alternative text looks like a placeholder and does not describe the figure.

**Fix:** Write what the figure tells readers, not the name of the file. If it tells them nothing, mark it as an artifact.

Clauses: WCAG 2.2, 1.1.1 (A)

### figure-background

**Background tagged as a figure.** A screen reader may announce an extra graphic when a shaded rectangle only sets a paragraph apart.

- `figure-background/paragraph` is a warning: Check whether this Figure is only a background.

**Fix:** Check what the rectangle behind the paragraph tells readers. If it only decorates the page, mark just the rectangle as an artifact and keep the paragraph tagged. If the colour conveys information, keep the Figure and explain the meaning in words.

Clauses: WCAG 2.2, 1.1.1 (A)

### figure-bbox

**Picture without its box.** The box says where the picture is and how large. Programs need it to show the picture enlarged, or in one column on a phone.

- `figure-bbox/missing` fails PDF/UA: Figure on a single page has no bounding box (/BBox).

**Fix:** Give the Figure a Layout attribute `/BBox` with its box on the page.

Clauses: ISO 14289-1:2014, 7.3; ISO 32000-1:2008, 14.8.5.4.3

### tagged-drawing

**Drawing that is no figure.** Lines and areas have no words. If they are a chart, nobody hears it, and if they are a decoration, they are in the way.

- `tagged-drawing/no-figure` is a warning: Lines or areas are tagged as content, but not as a Figure.

**Fix:** Mark them as an artifact, if they only decorate the page. If they show something, put them into a Figure with an `/Alt`.

Clauses: Matterhorn 01-001; WCAG 2.2, 1.1.1 (A)

### drawn-checkbox

**Check boxes drawn as shapes without text.** A check box and its mark drawn as lines beside text are silent to screen readers, so people hear all options without knowing which one is selected.

- `drawn-checkbox/no-alternative` is a warning: Check boxes are drawn as shapes beside text without a form field or text alternative.

**Fix:** Use interactive PDF check box form fields, or tag each drawn check box as a Figure (or Span) with `/Alt` or `/ActualText` stating whether it is checked or unchecked.

Clauses: Matterhorn 13-001; WCAG 2.2, 1.1.1 (A)

### drawn-icon

**Icon made of stacked symbol glyphs.** A pictographic icon built from overlapping symbol characters in separate text tags is read aloud as disconnected punctuation and shapes instead of one meaningful alternative text.

- `drawn-icon/stacked-glyphs` is a warning: Icon made of stacked symbol glyphs is tagged as separate text elements without a Figure.

**Fix:** Tag the composite icon as a single Figure with `/Alt` describing its meaning (or mark decorative shapes as artifacts and keep only the meaningful label).

Clauses: Matterhorn 13-001; WCAG 2.2, 1.1.1 (A)

### tagged-image

**Picture inside of a text.** The picture is part of a paragraph and has no text of its own, so a screen reader goes past it without a word.

- `tagged-image/no-alternative` is a warning: Image in the text is not in a Figure and has no alternative text.

**Fix:** Put the image into a Figure with an `/Alt`, or mark it as an artifact.

Clauses: Matterhorn 13-001; WCAG 2.2, 1.1.1 (A)

### formula-alt

**Formula without alternative text.** The signs of a formula are read one by one, and nobody hears what is above a line or raised. With a description or MathML, a program can say it as a person would.

- `formula-alt/blank-replacement` fails WCAG: Replacement text (/ActualText) of formula is blank.
  **Fix:** Write the formula into `/ActualText`, or remove this entry and write an `/Alt`.
- `formula-alt/missing` fails PDF/UA and WCAG: Formula has no alternative text.
  **Fix:** Write the formula in words into `/Alt`.

Clauses: ISO 14289-1:2014, 7.7; Matterhorn 17-002; WCAG 2.2, 1.1.1 (A)

### math-tagging

**Formula or MathML without a Formula tag.** Mathematical formulas tagged as plain text or loose MathML cannot be read accurately by assistive technology unless enclosed in a Formula element with alternative text or MathML.

- `math-tagging/outside` fails PDF/UA: MathML is outside any Formula element.
  **Fix:** Put the MathML elements into a Formula element.
- `math-tagging/plain-text` is a warning: Mathematical formula is tagged as plain text instead of Formula.
  **Fix:** Tag the mathematical formula as a Formula element with an `/Alt` text alternative or MathML.

Clauses: ISO 14289-2:2024, 8.2.5.29; ISO 14289-1:2014, 7.7; WCAG 2.2, 1.3.1 (A)

### media

**Film or sound that a person has to check.** People who do not hear need captions or a transcript, and people who do not see need a description. A program can find the film, but not whether these are right.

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

**Film or sound without alternative text.** If the clip cannot be played, or not be seen or heard, this text is all that is left.

- `media-clip-alt/blank` fails PDF/UA: Media clip alternate text (/Alt) is blank.
- `media-clip-alt/missing` fails PDF/UA: Media clip has no alternate text (/Alt).

**Fix:** Write what the clip shows into `/Alt` of its media clip data.

Clauses: ISO 14289-1:2014, 7.18.6.2; Matterhorn 28-015; ISO 32000-1:2008, Table 274

### media-clip-type

**Film or sound without its type.** The type tells a program how to play the clip. Without it, it may not start at all.

- `media-clip-type/missing` fails PDF/UA: Media clip has no content type (/CT).

**Fix:** Set `/CT` of the media clip data to its type, such as `video/mp4`.

Clauses: ISO 14289-1:2014, 7.18.6.2; Matterhorn 28-014; ISO 32000-1:2008, Table 274

## Links and annotations

### link-tagging

**Link without a Link tag.** A screen reader has a list of all links, and says “link” before each. Without the tag, the text looks like any other, and nobody knows that it leads somewhere.

- `link-tagging/untagged` fails PDF/UA and WCAG: Link is outside any Link structure element.
- `link-tagging/wrong-element` fails PDF/UA and WCAG: Link is outside any Link structure element.

**Fix:** Put the link and its text into one Link element, with an object reference (`/OBJR`) to the annotation.

Clauses: ISO 14289-1:2014, 7.18.5; Matterhorn 28-011; WCAG 2.2, 1.3.1 (A)

### link-description

**Link without a description.** PDF/UA asks for a description in the link itself, because some programs read it instead of the text on the page.

- `link-description/blank` fails PDF/UA: Link description (/Contents) is blank.
- `link-description/missing` fails PDF/UA: Link has no description (/Contents).

**Fix:** Write where the link leads into `/Contents` of its annotation.

Clauses: ISO 14289-1:2014, 7.18.5; Matterhorn 28-012; ISO 32000-1:2008, 14.9.3

### link-name

**Link without any text.** A screen reader says “link” and nothing else, or reads a long address. Nobody knows where it leads.

- `link-name/missing` fails WCAG: Link has no text, no text alternative, and no description.

**Fix:** Put the text of the link into its Link element. If a picture is the link, give it an `/Alt`.

Clauses: WCAG 2.2, 4.1.2 (A); WCAG 2.2, 2.4.4 (A)

### link-target

**Two links in one tag.** One tag has one name and one target. With two, nobody can choose which of them to open.

- `link-target/mixed` fails PDF/UA: Links to different targets share one element.

**Fix:** Use one Link element for each target.

Clauses: ISO 14289-2:2024, 8.2.5.20

### link-area

**Link text and clickable area differ.** A screen reader may announce a whole sentence as a link when only one word works. A reader who taps the second line of a wrapped link may get no response.

- `link-area/partial` is a warning: Some text in the Link tag falls outside its clickable area.

**Fix:** Check which words should be the link. Move unrelated text out of the Link tag. If the link wraps, make each line clickable and keep the areas together in one Link tag.

Clauses: Matterhorn 01-006; WCAG 2.2, 2.4.4 (A)

### link-color

**Link that only its colour shows.** About 1 in 12 men cannot tell some colours apart. If only a similar colour tells the link from the text, they do not find it.

- `link-color/similar` fails WCAG: Link differs from the text around it only by a similar colour.
- `link-color/unstyled` is a warning: Link has no visual cue distinguishing it from surrounding text.

**Fix:** Underline links, or choose a colour that has a contrast of at least 3:1 to the text around them.

Clauses: WCAG 2.2, 1.4.1 (A)

### link-destination

**Missing link destination.** A screen reader can announce the link correctly, yet following it leaves the reader searching for the promised section.

- `link-destination/missing` is a warning: Link points to a missing destination in this document.

**Fix:** Point the link to an existing page or restore its named destination. Open the exported PDF, tab to the link and press Enter to check where it leads.

Clauses: ISO 32000-1:2008, 12.3.2; ISO 32000-1:2008, 12.6.4.2

### link-map

**Link that depends on the place of the mouse.** The place of the pointer decides where the link leads. With a keyboard or a screen reader, there is no pointer.

- `link-map/on-server` is a warning for PDF/UA: Link sends the place of the mouse pointer to a server (/IsMap); readers need another way to do the same.

**Fix:** Use a link for each area of the picture instead of a map on a server.

Clauses: ISO 14289-1:2014, 7.18.5; Matterhorn 28-013

### url-text

**Web address that is no link.** Somebody who does not use a mouse would have to remember the address and type it. As a link, one key opens it.

- `url-text/no-link` fails quality: Web address in the text is not a link.

**Fix:** Make the web address a link, or write a text with a link instead of it.

Clauses: WCAG 2.2, 2.4.4 (A)

### annotation-alt

**Annotation without a description.** A stamp, a comment or an attached file is often only a small picture. Without a description, a screen reader cannot say what it is.

- `annotation-alt/blank` fails PDF/UA and WCAG: Annotation description (/Contents) is blank.
  **Fix:** Write a short description into `/Contents` of the annotation.
- `annotation-alt/different` fails PDF/UA: Annotation and its structure element have different descriptions (/Contents and /Alt).
  **Fix:** Write the same text into `/Contents` of the annotation and `/Alt` of its structure element, or remove one of them.
- `annotation-alt/missing` fails PDF/UA and WCAG: Annotation has no description.
  **Fix:** Write a short description into `/Contents` of the annotation.

Clauses: ISO 14289-1:2014, 7.18.1; Matterhorn 28-004; WCAG 2.2, 1.1.1 (A); ISO 14289-2:2024, 8.9.4.2

### annotation-tagging

**Annotation without a tag.** The tag says where in the text the annotation belongs. Without it, it may be read at the end of the page, or not at all.

- `annotation-tagging/untagged` fails PDF/UA and WCAG: Annotation is outside any Annot structure element.
- `annotation-tagging/wrong-element` fails PDF/UA and WCAG: Annotation is outside any Annot structure element.

**Fix:** Put the annotation into an Annot element, with an object reference (`/OBJR`) to it.

Clauses: ISO 14289-1:2014, 7.18.1; Matterhorn 28-002; WCAG 2.2, 1.3.1 (A); ISO 14289-2:2024, 8.9.2.3

### annotation-type

**Annotation of an unknown or forbidden type.** A program that does not know the type cannot say what it is, or how to use it.

- `annotation-type/forbidden` fails PDF/UA: Page has an annotation of a type that PDF/UA-2 forbids.
  **Fix:** Remove the Sound or Movie annotation. PDF 2.0 has RichMedia and Screen annotations for this.
- `annotation-type/missing` fails PDF/UA: Annotation does not say what type it is (/Subtype).
  **Fix:** Give the annotation its `/Subtype`.

Clauses: ISO 14289-2:2024, 8.9.2.4.11; ISO 14289-1:2014, 6.1; ISO 32000-1:2008, 12.5.2

### annotations

**Annotations that were not checked.** The file has so many of them on so many pages that PAVE stopped. That is no problem of the document for its readers.

- `annotations/not-checked` was not checked for PDF/UA, WCAG and quality: Pages share long lists of annotations, which were not checked on all of them.

**Fix:** Give each page a list of annotations of its own. [Limits](limits.md) says how many are read.

### hidden-annotation

**Hidden annotation in the tags.** Nobody sees it on the page, but a screen reader reads it aloud.

- `hidden-annotation/tagged` fails PDF/UA: Annotation that is never shown is tagged as content.

**Fix:** Remove the hidden annotation from the structure tree, or show it.

Clauses: ISO 14289-2:2024, 8.9.2.2

### popup-tagging

**Popup window in the tags.** The window only repeats the comment that it belongs to, so people hear it twice.

- `popup-tagging/tagged` fails PDF/UA: Popup window of a comment is tagged as content.

**Fix:** Remove the Popup annotation from the structure tree. The comment that it belongs to is enough.

Clauses: ISO 14289-2:2024, 8.9.2.4.9

### printer-mark

**Printer's mark in the content.** Marks for cutting and colours are for the print shop. Read aloud, they only are in the way.

- `printer-mark/content` fails PDF/UA: Printer's mark paints something that is not marked as an artifact.
- `printer-mark/not-checked` was not checked for PDF/UA: What a printer's mark paints could not be read.
- `printer-mark/tagged` fails PDF/UA: Printer's mark is tagged as content; it must be an artifact.

**Fix:** Mark what the printer's mark paints as an artifact, and keep it out of the structure tree.

Clauses: ISO 14289-1:2014, 7.18.8; Matterhorn 28-018; Matterhorn 28-017

### trap-network

**Trap network in the file.** This is for printing in several colours, and PDF/UA forbids it. No reader has a use for it.

- `trap-network/present` fails PDF/UA: Page has a trap network annotation, which PDF/UA forbids.

**Fix:** Remove the TrapNet annotation. Only printing houses need it.

Clauses: ISO 14289-1:2014, 7.18.2; Matterhorn 28-007

### tab-order

**The Tab key goes through the page in another order.** People without a mouse go from field to field with the Tab key. If the order is not that of the tags, the focus jumps across the page.

- `tab-order/not-stated` fails PDF/UA and WCAG: Page has annotations, but does not state their tab order (/Tabs is not A, S or W).
- `tab-order/not-structure` fails PDF/UA and WCAG: Page has annotations, but its tab order does not follow the structure (/Tabs is not S).

**Fix:** Set `/Tabs` of the page to `/S`, so that the tab key follows the structure.

Clauses: ISO 14289-2:2024, 8.9.3.3; WCAG 2.2, 2.4.3 (A); ISO 14289-1:2014, 7.18.3; Matterhorn 28-008; Matterhorn 28-009

### rich-text

**Formatted text that differs from the plain text.** Some programs show the text with formatting and others the plain one. If they differ, people get different information.

- `rich-text/different` fails PDF/UA: Text with formatting differs from the plain text for it.

**Fix:** Let the text with formatting (`/RC` or `/RV`) say the same as the plain one (`/Contents` or `/V`).

Clauses: ISO 14289-2:2024, 8.9.2.3; ISO 14289-2:2024, 8.10.3.3

## Forms

### widget-tagging

**Form field without a tag.** The tag says where the field belongs in the text. Without it, a screen reader may leave the field out while it reads the form.

- `widget-tagging/untagged` fails PDF/UA and WCAG: Form field is outside any Form structure element.
- `widget-tagging/wrong-element` fails PDF/UA and WCAG: Form field is outside any Form structure element.

**Fix:** Put the form field into a Form element, with an object reference (`/OBJR`) to it.

Clauses: ISO 14289-1:2014, 7.18.4; Matterhorn 28-010; WCAG 2.2, 1.3.1 (A)

### form-element

**Form tag without exactly one field.** A Form element stands for one field. With none or several, a program cannot tell which one is meant.

- `form-element/no-field` fails PDF/UA: Form element has no form field.
  **Fix:** If people can fill in the field, refer to it from the Form element (`/OBJR`). If the page only shows a filled field, say which kind it is with the attribute `Role` of `PrintField`: `rb`, `cb`, `pb` or `tv`. Delete a Form element that is empty, and tag text that is no field as P.
- `form-element/other-content` fails PDF/UA: Form element holds more than its form field.
  **Fix:** Leave only the field in the Form element, and tag the text beside it, such as its label, as P or Span.
- `form-element/several-widgets` fails PDF/UA: Form element holds more than one form field.
  **Fix:** Give each form field a Form element of its own.

Clauses: ISO 14289-1:2014, 7.18.4; Matterhorn 24-001; ISO 32000-1:2008, 14.8.4.5; ISO 14289-2:2024, 8.10.1

### field-name

**Form field without a name.** A screen reader says “edit field” and nothing else. The label is next to it on the page, but nobody hears what belongs into the field.

- `field-name/missing` fails PDF/UA and WCAG: Form field has no accessible name (/TU or /Alt).

**Fix:** Write what to fill in into the tooltip of the field (`/TU`), such as "Date of birth".

Clauses: ISO 14289-1:2014, 7.18.1; Matterhorn 28-005; WCAG 2.2, 4.1.2 (A)

### field-name-quality

**Form field with a name such as “Text1”.** The program that made the form gave the name. It is read aloud, but does not say what belongs into the field.

- `field-name-quality/placeholder` is a warning: Name of the form field (/TU) looks like a placeholder.

**Fix:** Replace the tooltip (`/TU`) by one that says what to fill in, such as "Date of birth".

Clauses: WCAG 2.2, 4.1.2 (A)

### field-label

**Form field without a label.** The label ties the words on the page to the field. PDF/UA-2 asks for it or for a description, so that people know what to fill in.

- `field-label/actions` fails PDF/UA: Form field with actions has no description (/Contents).
  **Fix:** Write into `/Contents` of the field what it is for and what its actions do.
- `field-label/missing` fails PDF/UA: Form field has neither a label (Lbl) nor a description (/Contents).
  **Fix:** Put the visible label into a Lbl inside the Form element, or write a description into `/Contents` of the field.

Clauses: ISO 14289-2:2024, 8.10.2.3

### field-outline

**Form field that can hardly be seen.** If only a pale line shows where the field is, people with low vision do not find it.

- `field-outline/low-contrast` fails WCAG: Form field can only be recognised by a border or background with too little contrast.
- `field-outline/not-checked` was not checked for WCAG: What is painted at a form field could not be read.

**Fix:** Give the field a border or a background that has a contrast of at least 3:1 to what is around it.

Clauses: WCAG 2.2, 1.4.11 (AA)

### change-on-focus

**Something happens as soon as a field gets the focus.** People who use the Tab key go through all fields to know the form. If one of them opens a window or sends the form, they are somewhere else without a warning.

- `change-on-focus/leaves` fails WCAG: Field opens something else or sends the form as soon as it gets the focus.
- `change-on-focus/unexpected` is a warning: Field may take readers to another place as soon as it gets the focus.

**Fix:** Remove the action that runs when the field gets the focus (`/Fo`), and let a button do this.

Clauses: WCAG 2.2, 3.2.1 (A)

### change-on-input

**Something happens as soon as a value changes.** Somebody chooses the first entry of a list with the keyboard, and is on another page. People who do not see it may not notice.

- `change-on-input/unexpected` is a warning: Field may take readers to another place when its value changes.

**Fix:** Let a button do this, or say before the field what will happen.

Clauses: WCAG 2.2, 3.2.2 (A)

### widget-size

**Form field without a size.** Nobody sees it, but it is announced as a field, so people look for what they have to fill in.

- `widget-size/zero` fails PDF/UA: Form field without a size is tagged as content.

**Fix:** Remove the field from the structure tree, or give it a size.

Clauses: ISO 14289-2:2024, 8.9.2.4.13

### xfa-form

**XFA form.** Few programs can open this kind of form. In all others, people only see a page that asks them to use another program. PDF 2.0 advises against it.

- `xfa-form/dynamic` fails PDF/UA: Document is a dynamic XFA form, which PDF/UA forbids.
- `xfa-form/present` fails PDF/UA: Document has an XFA form, which PDF/UA-2 forbids.

**Fix:** Convert the form to a normal PDF form (AcroForm), and remove `/XFA`.

Clauses: ISO 14289-1:2014, 7.15; Matterhorn 25-001; ISO 14289-2:2024, 8.10.1

## Notes and tables of contents

### note-id

**Footnote without an ID.** With the ID, the text can refer to its note. Without it, a program cannot lead people there and back.

- `note-id/missing` fails PDF/UA: Note has no /ID.

**Fix:** Give the Note an `/ID`.

Clauses: ISO 14289-1:2014, 7.9; Matterhorn 19-003

### note-id-unique

**Two footnotes with the same ID.** A program that looks for the note finds the first one, which may be the wrong one.

- `note-id-unique/duplicate` fails PDF/UA: Two or more notes share the same /ID.

**Fix:** Give each Note an `/ID` of its own.

Clauses: ISO 14289-1:2014, 7.9; Matterhorn 19-004

### note-label

**Footnote whose number has no tag.** The number is what ties a note to its place in the text. Without its own tag it is read as part of the sentence.

- `note-label/missing` is a warning: Note has no label (Lbl).

**Fix:** Put the number or the sign of the note into a Lbl.

Clauses: Matterhorn 19-001; ISO 32000-1:2008, Table 338

### note-reference

**Footnote that nothing leads to.** Everybody else looks down for a second. With a screen reader, the way to a note is a link, and without one people have to search for it.

- `note-reference/none` is a warning: No link leads to this note.

**Fix:** Link the number in the text to the note.

Clauses: WCAG 2.2, 2.4.4 (A); Matterhorn 19-002

### note-in-paragraph

**Footnote in the middle of a paragraph.** The note is read in the middle of a sentence, and people lose track of what it is about.

- `note-in-paragraph/nested` is a warning: Note is nested inside a paragraph.

**Fix:** Put the Note after the paragraph instead of into it.

Clauses: Matterhorn 09-002

### note-tagging

**Footnote without a Note tag.** Footnotes tagged as plain paragraphs or table rows interrupt the surrounding prose or table and cannot be navigated as notes by assistive technology.

- `note-tagging/untagged` is a warning: Footnote is not tagged as a Note.

**Fix:** Tag each footnote as a Note (or FENote) element instead of a paragraph or table row, and link the reference to it.

Clauses: ISO 32000-1:2008, Table 338; ISO 32000-2:2020, 14.8.4.7.2; WCAG 2.2, 1.3.1 (A)

### note-text

**Several footnotes in one Note.** Each footnote or endnote belongs in its own Note element so assistive technology can jump to a single note and announce where it ends.

- `note-text/several` is a warning: One Note element holds more than one note.

**Fix:** Put each note in its own Note (or FENote) element.

Clauses: ISO 32000-1:2008, Table 338; ISO 32000-2:2020, 14.8.4.7.2; WCAG 2.2, 1.3.1 (A)

### note-type

**Footnote with an old or unknown type.** PDF/UA-2 has its own tag for notes, which says whether one is at the bottom of the page or at the end. Programs can then offer the way back.

- `note-type/old` fails PDF/UA: Note has the type of PDF 1.7: PDF/UA-2 asks for FENote.
  **Fix:** Use FENote instead of Note.
- `note-type/unknown` fails PDF/UA: Note is neither a Footnote nor an Endnote (NoteType).
  **Fix:** Set the attribute `/NoteType` of the FENote to `Footnote` or `Endnote`.

Clauses: ISO 14289-2:2024, 8.2.5.14

### toc-link

**Table of contents without links.** The page number helps on paper. In a file, people want to open the chapter, and without a link they have to find it themselves.

- `toc-link/missing` is a warning: Table of contents entry has no link.
  **Fix:** Link the entry to its section. Word, LibreOffice and InDesign do this in tables of contents that they make.
- `toc-link/multiple` is a warning: Table of contents entry has more than one link.
  **Fix:** Use one link for the whole entry.

Clauses: WCAG 2.2, 2.4.5 (AA)

### toc-reference

**Entry of the contents that does not name its heading.** PDF 2.0 can tie an entry to the heading itself. That stays right if pages are added or removed.

- `toc-reference/missing` fails PDF/UA: Table of contents entry does not name the element that it stands for (/Ref).

**Fix:** Name the structure element of the section in `/Ref` of the TOCI.

Clauses: ISO 14289-2:2024, 8.2.5.8

### toc-tagging

**Table of contents without its tags.** With them, a screen reader says that a table of contents starts, and people can skip it or go through it entry by entry. Without them, they hear a row of short paragraphs that end with numbers.

- `toc-tagging/paragraphs` is a warning: Table of contents is not tagged as one.

**Fix:** Let your program make the table of contents, or tag it as TOC with a TOCI for each entry.

Clauses: ISO 14289-1:2014, 7.1; Matterhorn 01-006; WCAG 2.2, 1.3.1 (A)

### toc-target

**Entry of the contents that leads to the wrong place.** People trust the entry. If it opens another chapter, those who do not see the page may notice it only after a while.

- `toc-target/invalid` is a warning: Link of this table of contents entry has no valid target.
- `toc-target/not-a-heading` is a warning: Title that this table of contents entry leads to is not tagged as a heading or caption.
- `toc-target/wrong-heading` is a warning: Table of contents entry does not lead to the matching heading.

**Fix:** Let the entry lead to the heading with the same text, and tag this as H1 to H6. Updating the table of contents in the source document usually does this.

Clauses: WCAG 2.2, 2.4.4 (A)

## Contrast

### text-contrast

**Text with too little contrast.** Pale grey on white is hard to read for people with low vision, for older people, and for everybody in the sun or on a bad printer.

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

**Font that is not in the file.** The program that opens the file takes another font. Letters can look different, run into each other or be missing, and special signs can turn into others.

- `font-embedding/not-embedded` fails PDF/UA: Font program is not embedded in the file.

**Fix:** Embed all fonts when you export the file. If the licence of a font forbids this, use another one.

Clauses: ISO 14289-1:2014, 7.21.4.1; Matterhorn 31-009

### font-glyphs

**Letters that the font does not have.** The page shows an empty box, or nothing. Neither the eye nor a screen reader gets the letter.

- `font-glyphs/missing` fails PDF/UA: Text uses a glyph that the embedded font program does not have.
- `font-glyphs/notdef` fails PDF/UA: Text uses the .notdef glyph, which stands for no character.

**Fix:** Use a font that has this character, and export the file again.

Clauses: ISO 14289-1:2014, 7.21.4.1; Matterhorn 31-011; ISO 14289-1:2014, 7.21.8; Matterhorn 31-030

### font-widths

**Widths of letters that do not fit the font.** The distances between letters come from this list. If it is wrong, letters overlap, and a program may read two words as one.

- `font-widths/mismatch` fails PDF/UA: Glyph widths in the font dictionary differ from the embedded font program.

**Fix:** Write the widths of the embedded font program into `/Widths` or `/W`. Exporting the file again usually does this.

Clauses: ISO 14289-1:2014, 7.21.5; Matterhorn 31-016

### font-subset

**List of letters that does not fit the font.** A font in a file often only has the letters that are used, with a list of them. If the list is wrong, some programs show the text wrongly or refuse the font.

- `font-subset/charset-extra` fails PDF/UA: /CharSet lists a glyph that the embedded font program does not have.
- `font-subset/charset-incomplete` fails PDF/UA: /CharSet does not list every glyph of the embedded font program.
- `font-subset/cidset-extra` is a warning for PDF/UA: /CIDSet lists a glyph that the embedded font program does not have.
- `font-subset/cidset-incomplete` fails PDF/UA: /CIDSet does not list every glyph of the embedded font program.

**Fix:** Remove the `/CIDSet` or `/CharSet`, or embed the font again with a program that writes it completely.

Clauses: ISO 14289-1:2014, 7.21.4.2; Matterhorn 31-013; ISO 32000-1:2008, 9.8; Matterhorn 31-012; Matterhorn 31-015; Matterhorn 31-014

### font-program

**Font that is damaged or of another format.** Some viewers cannot use such a font. They take another one, or show no text.

- `font-program/not-checked` was not checked for PDF/UA: Embedded font program cannot be read and was not checked.
- `font-program/other-format` fails PDF/UA: Embedded font program is not of the format that the file says.

**Fix:** Embed the font again. The one in the file is damaged, too large, of an unknown kind, or not of the format that its `/Subtype` says.

Clauses: ISO 14289-1:2014, 7.21.4.1; ISO 32000-1:2008, 9.9

### unicode-mapping

**Text that cannot be read aloud or searched.** The page shows letters, but the file does not say which ones. A screen reader reads nonsense or nothing, and neither search nor copy works.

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

**Signs without a meaning in Unicode.** The font shows an arrow or a check mark, but its code means nothing outside of this font. A screen reader leaves it out.

- `private-use/in-content` fails PDF/UA: Content has characters without a standard meaning (private use area), and no text stands for them.
  **Fix:** Write what the symbol means into `/ActualText` or `/Alt`.
- `private-use/in-text` fails PDF/UA: Text for assistive technology has characters without a standard meaning (private use area).
  **Fix:** Replace these characters in `/Alt`, `/ActualText` or the other text by normal ones or by words.

Clauses: ISO 14289-2:2024, 8.4.3; ISO 14289-2:2024, 8.6

### cid-ordering

**Font and character map of different collections.** Fonts for Chinese, Japanese and Korean number their characters. If the font and the map use different lists, the page shows other characters.

- `cid-ordering/mismatch` fails PDF/UA: CID font and its CMap name different character collection orderings.

**Fix:** Embed the font with the CMap `Identity-H`, or give both the same `/Ordering`.

Clauses: ISO 14289-1:2014, 7.21.3.1; Matterhorn 31-002

### cid-registry

**Font and character map of different publishers.** The two use lists of characters by different publishers, so a number may stand for another character.

- `cid-registry/mismatch` fails PDF/UA: CID font and its CMap name different character collection registries.

**Fix:** Embed the font with the CMap `Identity-H`, or give both the same `/Registry`.

Clauses: ISO 14289-1:2014, 7.21.3.1; Matterhorn 31-001

### cid-supplement

**Font and character map of different versions.** The list of characters grows with each version. With an older font, some characters are missing.

- `cid-supplement/too-high` fails PDF/UA: CID font is made for a newer character collection supplement than its CMap.
- `cid-supplement/too-low` fails PDF/UA: CID font supports an older character collection supplement than its CMap needs.

**Fix:** Embed the font with the CMap `Identity-H`, or let the `/Supplement` of both fit.

Clauses: ISO 14289-2:2024, 8.4.5.3.1; ISO 14289-1:2014, 7.21.3.1; Matterhorn 31-003

### cid-to-gid-map

**Font without the table that finds its letters.** This table leads from a character to its shape in the font. Without it, a program may show the wrong letters.

- `cid-to-gid-map/invalid` fails PDF/UA: Embedded TrueType CID font lacks a usable /CIDToGIDMap (a stream or Identity).

**Fix:** Give the font a `/CIDToGIDMap`: the name `Identity` or a stream.

Clauses: ISO 14289-1:2014, 7.21.3.2; Matterhorn 31-004; Matterhorn 31-005

### cmap-embedding

**Character map that is not in the file.** The map says which character each code stands for. If it is not in the file, a program that does not know it can neither show nor read the text.

- `cmap-embedding/not-embedded` fails PDF/UA: Font uses a CMap that is neither embedded nor predefined (ISO 32000-1, Table 118).

**Fix:** Embed the CMap, or use a predefined one such as `Identity-H`.

Clauses: ISO 14289-1:2014, 7.21.3.3; Matterhorn 31-006

### cmap-parent

**Character map that builds on an unknown one.** A part of the map is somewhere else, and nobody can expect a program to have it. Then some characters are missing.

- `cmap-parent/not-predefined` fails PDF/UA: Embedded CMap builds on another CMap that is not predefined (ISO 32000-1, Table 118).

**Fix:** Embed a CMap that builds on no other one (`/UseCMap`), or only on a predefined one.

Clauses: ISO 14289-1:2014, 7.21.3.3; Matterhorn 31-008

### cmap-writing-mode

**Character map that is both horizontal and vertical.** The file says at one place that the text runs across, and at another that it runs down. Programs place the characters differently.

- `cmap-writing-mode/mismatch` fails PDF/UA: Embedded CMap declares one writing mode in its dictionary and another in its data.

**Fix:** Set `/WMode` in the dictionary of the CMap to the value in its data.

Clauses: ISO 14289-1:2014, 7.21.3.3; Matterhorn 31-007

### symbolic-truetype

**Symbol font with an encoding.** A font of symbols has its own numbering. A second one next to it makes some programs show other signs.

- `symbolic-truetype/has-encoding` fails PDF/UA: Symbolic TrueType font must not have an /Encoding entry.

**Fix:** Remove `/Encoding` from the font, or mark it as non-symbolic in `/Flags` if it has normal letters.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-024

### truetype-cmap

**Font without a fitting character map.** Without the right map inside the font, programs guess which shape belongs to a code, and do not all guess the same.

- `truetype-cmap/ambiguous` fails PDF/UA: Embedded program of a symbolic TrueType font has several character maps and none is Microsoft Symbol (3,0).
- `truetype-cmap/no-unicode` fails PDF/UA: Encoding has /Differences but the embedded TrueType program has no Microsoft Unicode (3,1) character map.
- `truetype-cmap/none` fails PDF/UA: Embedded program of a TrueType font has no character map that fits its use.

**Fix:** Embed the font again with another program. The character map in the embedded font does not fit the way in which the PDF uses it.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-026; ISO 32000-1:2008, 9.6.6.4; Matterhorn 31-023; Matterhorn 31-017; Matterhorn 31-025

### truetype-encoding

**Font with an unusual encoding.** PDF/UA allows two encodings for such fonts, because all programs know them. With another one, letters may be shown or read wrongly.

- `truetype-encoding/unsupported` fails PDF/UA: Non-symbolic TrueType font is not based on MacRomanEncoding or WinAnsiEncoding.

**Fix:** Use `WinAnsiEncoding` or `MacRomanEncoding` for the font, or embed it as a composite font with `Identity-H`.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-019; Matterhorn 31-020; Matterhorn 31-021

### truetype-glyph-names

**Letters with names that nobody knows.** Programs find out the character from the name of the letter. With a name that is not in the common list, they cannot.

- `truetype-glyph-names/unlisted` fails PDF/UA: TrueType /Differences array uses glyph names outside the Adobe Glyph List.

**Fix:** Use names of the Adobe Glyph List in `/Differences`, or embed the font as a composite font with `Identity-H`.

Clauses: ISO 14289-1:2014, 7.21.6; Matterhorn 31-022

## Attachments, layers and other files

### embedded-file-name

**Attached file without a name.** The name is all that people hear before they open an attachment. Without it, they do not know what they get.

- `embedded-file-name/blank` fails PDF/UA: Embedded file name in /F or /UF is blank.
- `embedded-file-name/missing` fails PDF/UA: Embedded file lacks a file name in /F or /UF.

**Fix:** Write the name of the attached file into `/F` and `/UF` of its file specification.

Clauses: ISO 14289-1:2014, 7.11; Matterhorn 21-001

### embedded-file-description

**Attached file without a description.** A name such as “data2.xlsx” does not say what is in the file. The description does.

- `embedded-file-description/missing` fails PDF/UA: Embedded file has no description (/Desc).

**Fix:** Write what the attached file is into `/Desc` of its file specification.

Clauses: ISO 14289-2:2024, 8.14.1

### file-relationship

**Attached file without its purpose.** It may be the source of the document, its data, or another form of it. With this entry, a program can offer the right one.

- `file-relationship/missing` fails PDF/UA: Attached file does not say what it is for the document (/AFRelationship).

**Fix:** Set `/AFRelationship` of the file specification, for example to `Source`, `Data` or `Supplement`.

Clauses: ISO 14289-2:2024, 8.9.2.4.10

### layer-name

**Layers without a name.** A program lists the sets of layers by their names. Without one, people cannot choose.

- `layer-name/missing` fails PDF/UA: Layer configuration has no name.

**Fix:** Give each configuration of the layers (`/OCProperties`) a `/Name`.

Clauses: ISO 14289-1:2014, 7.10; Matterhorn 20-001; Matterhorn 20-002

### layer-auto-state

**Layers that switch by themselves.** Content appears or disappears with the zoom or when the page is printed. The tags do not change with it, so people may hear what is not there.

- `layer-auto-state/present` fails PDF/UA: Layer configuration switches layers automatically (/AS entry).

**Fix:** Remove `/AS` from the configurations of the layers (`/OCProperties`).

Clauses: ISO 14289-1:2014, 7.10; Matterhorn 20-003

### reference-xobject

**Page that shows a part of another file.** If the other file is not there, the content is missing. Its tags are not in this file in any case.

- `reference-xobject/present` fails PDF/UA: Page content is imported from another file (reference XObject).

**Fix:** Copy the content into this file, and remove `/Ref` from the form XObject.

Clauses: ISO 14289-1:2014, 7.20; Matterhorn 30-001

## Damaged files

### file-syntax

**Damaged part of the file.** Each program repairs such a place in its own way, or gives up. So one person may read the whole text, and another only a part.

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

**Page that cannot be found.** The file counts pages that no program can open. What was on them is lost for everybody.

- `page-tree/missing-page` fails PDF/UA: Page cannot be found.
- `page-tree/no-pages` fails PDF/UA: Document has no page that can be found.
- `page-tree/not-checked` was not checked for PDF/UA, WCAG and quality: Pages that cannot be found were not checked.

**Fix:** The file is damaged. Export it again from its source, or repair it with another program.

Clauses: ISO 14289-1:2014, 6.1; ISO 32000-1:2008, 7.7.3

### page-content

**Page that could not be fully checked.** A part of the page is damaged or unusually large, so PAVE does not know whether it is right.

- `page-content/not-checked` was not checked for PDF/UA, WCAG and quality: Page content could not be fully checked.

**Fix:** Save the file again with another program. The content of this page is damaged or over one of the [limits](limits.md).

Clauses: ISO 14289-1:2014, 6.1; ISO 32000-1:2008, 7.8
