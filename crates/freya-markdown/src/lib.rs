use std::{
    borrow::Cow,
    mem,
};

#[cfg(feature = "remote-asset")]
use freya_components::Url;
#[cfg(feature = "remote-asset")]
use freya_components::image_viewer::ImageViewer;
#[cfg(feature = "router")]
use freya_components::link::{
    Link,
    LinkTooltip,
};
use freya_components::{
    define_theme,
    density::PaddingRole,
    get_theme_or_default,
    selectable_text::SelectableText,
    table::{
        Table,
        TableRow,
    },
    theming::{
        macros::Preference,
        themes::ColorRole,
    },
};
use freya_core::{
    elements::rect::Rect,
    integration::default_monospace_fonts,
    prelude::*,
};
use pulldown_cmark::{
    Event,
    HeadingLevel,
    Options,
    Parser,
    Tag,
    TagEnd,
};
use torin::prelude::*;

#[cfg(feature = "code-editor")]
mod code_editor;
#[cfg(feature = "code-editor")]
use code_editor::CodeBlockEditor;

define_theme! {
    %[component]
    pub MarkdownViewer {
        %[fields]
        color: Color,
        color_link: Color,
        background_code: Color,
        color_code: Color,
        background_blockquote: Color,
        border_blockquote: Color,
        background_divider: Color,
        heading_h1: f32,
        heading_h2: f32,
        heading_h3: f32,
        heading_h4: f32,
        heading_h5: f32,
        heading_h6: f32,
        paragraph_size: f32,
        code_font_size: f32,
        table_font_size: f32,
        code_block_padding: Gaps,
        blockquote_padding: Gaps,
    }
}

fn markdown_theme_preference() -> MarkdownViewerThemePreference {
    MarkdownViewerThemePreference {
        color: Preference::Reference(ColorRole::TextPrimary.key()),
        color_link: Preference::Reference(ColorRole::TextHighlight.key()),
        background_code: Preference::Reference(ColorRole::SurfaceTertiary.key()),
        color_code: Preference::Reference(ColorRole::TextPrimary.key()),
        background_blockquote: Preference::Reference(ColorRole::SurfaceTertiary.key()),
        border_blockquote: Preference::Reference(ColorRole::SurfacePrimary.key()),
        background_divider: Preference::Reference(ColorRole::Border.key()),
        heading_h1: Preference::Specific(32.0),
        heading_h2: Preference::Specific(28.0),
        heading_h3: Preference::Specific(24.0),
        heading_h4: Preference::Specific(20.0),
        heading_h5: Preference::Specific(18.0),
        heading_h6: Preference::Specific(16.0),
        paragraph_size: Preference::Specific(16.0),
        code_font_size: Preference::Specific(14.0),
        table_font_size: Preference::Specific(14.0),
        code_block_padding: PaddingRole::RELAXED.into(),
        blockquote_padding: PaddingRole::RELAXED.into(),
    }
}

/// Markdown viewer component.
///
/// Renders markdown content with support for:
/// - Headings (h1-h6)
/// - Paragraphs
/// - Bold, italic, ~~struck~~ and <u>underlined</u> text
/// - Code (inline and blocks)
/// - Lists (ordered, unordered and task lists)
/// - Tables
/// - Images
/// - Links
/// - Blockquotes
/// - Horizontal rules
/// - Custom inline elements (see [`MarkdownViewer::inline_element`])
///
/// With the `code-editor` feature enabled, code blocks are rendered with the
/// `CodeEditor` component for syntax highlighting. Otherwise they fall back to
/// plain monospace text.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     MarkdownViewer::new("# Hello World\n\nThis is **bold** and *italic* text.")
/// }
/// ```
#[derive(PartialEq)]
pub struct MarkdownViewer {
    content: Cow<'static, str>,
    layout: LayoutData,
    key: DiffKey,
    pub(crate) theme: Option<MarkdownViewerThemePartial>,
    inline_element: Option<Callback<String, Option<Element>>>,
    selectable: bool,
    code_editor_font_family: Cow<'static, str>,
    #[cfg(feature = "code-editor")]
    language_resolver: Option<code_editor::LanguageResolver>,
}

impl MarkdownViewer {
    pub fn new(content: impl Into<Cow<'static, str>>) -> Self {
        Self {
            content: content.into(),
            layout: LayoutData::default(),
            key: DiffKey::None,
            theme: None,
            inline_element: None,
            selectable: true,
            code_editor_font_family: default_monospace_fonts()[0].clone(),
            #[cfg(feature = "code-editor")]
            language_resolver: None,
        }
    }

    /// Set a handler for custom inline elements.
    ///
    /// Each raw inline HTML tag in a paragraph (for example `<rust-logo/>`) is passed to the
    /// `handler`, which returns the element to inline, or `None` to keep the tag as plain text.
    ///
    /// ```rust
    /// # use freya::prelude::*;
    /// fn app() -> impl IntoElement {
    ///     MarkdownViewer::new("Made with Rust <rust-logo/> btw")
    ///         .inline_element(|html: String| html.starts_with("<rust-logo").then(|| "🦀"))
    /// }
    /// ```
    pub fn inline_element<ReturnedElement: IntoElement + 'static>(
        mut self,
        handler: impl Into<Callback<String, Option<ReturnedElement>>>,
    ) -> Self {
        let handler = handler.into();
        self.inline_element = Some(Callback::new(move |html| {
            handler.call(html).map(IntoElement::into_element)
        }));
        self
    }

    /// Whether the text can be selected (the default). Unselectable text is plain paragraphs:
    /// lighter, and a press on it reaches the elements around it; its links open on a press.
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// Sets the font family used for code blocks. Defaults to Freya's first monospace family.
    pub fn code_editor_font_family(mut self, font_family: impl Into<Cow<'static, str>>) -> Self {
        self.code_editor_font_family = font_family.into();
        self
    }

    /// Sets a resolver mapping a code block's language to an `EditorLanguage` for highlighting.
    #[cfg(feature = "code-editor")]
    pub fn code_editor_language(
        mut self,
        resolver: impl Into<code_editor::LanguageResolver>,
    ) -> Self {
        self.language_resolver = Some(resolver.into());
        self
    }
}

impl KeyExt for MarkdownViewer {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl LayoutExt for MarkdownViewer {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for MarkdownViewer {}

#[derive(Clone)]
enum MarkdownElement {
    Heading {
        level: HeadingLevel,
        spans: Vec<TextSpan>,
    },
    Paragraph {
        content: Vec<Inline>,
    },
    CodeBlock {
        code: String,
        #[cfg_attr(not(feature = "code-editor"), allow(dead_code))]
        language: Option<String>,
    },
    List(List),
    Image {
        url: String,
        alt: String,
    },
    #[cfg_attr(not(feature = "router"), allow(dead_code))]
    Link {
        url: String,
        title: Option<String>,
        content: Vec<Inline>,
    },
    Blockquote {
        content: Vec<Inline>,
    },
    Table {
        headers: Vec<Vec<TextSpan>>,
        rows: Vec<Vec<Vec<TextSpan>>>,
    },
    HorizontalRule,
}

/// A markdown list, ordered when `start` is present.
#[derive(Clone)]
struct List {
    start: Option<u64>,
    items: Vec<ListItem>,
}

/// A list item's inline content plus the lists nested under it.
#[derive(Clone)]
struct ListItem {
    content: Vec<Inline>,
    nested_lists: Vec<List>,
}

/// A piece of a paragraph's content: styled text, an image or an inline link flowing within the text.
#[derive(Clone)]
enum Inline {
    Span(TextSpan),
    Image {
        url: String,
        alt: String,
    },
    #[cfg_attr(not(feature = "router"), allow(dead_code))]
    Link {
        url: String,
        title: Option<String>,
        content: Vec<Inline>,
    },
    /// A raw inline HTML tag, resolved at render time by [`MarkdownViewer::inline_element`].
    Html(String),
}

/// Represents styled text spans within markdown.
#[derive(Clone, Debug)]
struct TextSpan {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    /// `~~struck~~`.
    strike: bool,
    /// `<u>underlined</u>` (markdown has no syntax of its own for it).
    underline: bool,
}

impl TextSpan {
    fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: false,
            italic: false,
            code: false,
            strike: false,
            underline: false,
        }
    }
}

/// `<u>` (or `</u>` when `closing`), any case, spaces allowed.
fn is_underline_tag(html: &str, closing: bool) -> bool {
    let tag: String = html.chars().filter(|c| !c.is_whitespace()).collect();
    tag.eq_ignore_ascii_case(if closing { "</u>" } else { "<u>" })
}

fn parse_markdown(content: &str) -> Vec<MarkdownElement> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(content, options);
    let mut elements = Vec::new();
    let mut current_spans: Vec<TextSpan> = Vec::new();
    let mut current_content: Vec<Inline> = Vec::new();
    let mut list_stack: Vec<List> = Vec::new();
    let mut item_stack: Vec<ListItem> = Vec::new();

    let mut in_heading: Option<HeadingLevel> = None;
    let mut in_paragraph = false;
    let mut in_code_block = false;
    let mut code_block_content = String::new();
    let mut code_block_language: Option<String> = None;
    let mut in_blockquote = false;
    let mut blockquote_content: Vec<Inline> = Vec::new();

    let mut in_table_cell = false;
    let mut table_headers: Vec<Vec<TextSpan>> = Vec::new();
    let mut table_rows: Vec<Vec<Vec<TextSpan>>> = Vec::new();
    let mut current_table_row: Vec<Vec<TextSpan>> = Vec::new();
    let mut current_cell_spans: Vec<TextSpan> = Vec::new();

    let mut in_link = false;
    let mut link_url: Option<String> = None;
    let mut link_title: Option<String> = None;
    let mut link_content: Vec<Inline> = Vec::new();

    let mut in_image = false;
    let mut image_url = String::new();
    let mut image_title = String::new();
    let mut image_alt = String::new();

    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut underline = false;

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    in_heading = Some(level);
                    current_spans.clear();
                }
                Tag::Paragraph => {
                    if in_blockquote {
                        // Paragraphs inside blockquotes
                    } else if !item_stack.is_empty() {
                        // Paragraphs inside list items
                    } else {
                        in_paragraph = true;
                        current_spans.clear();
                        current_content.clear();
                    }
                }
                Tag::CodeBlock(kind) => {
                    in_code_block = true;
                    code_block_content.clear();
                    code_block_language = match kind {
                        pulldown_cmark::CodeBlockKind::Fenced(lang) => {
                            let lang_str = lang.to_string();
                            if lang_str.is_empty() {
                                None
                            } else {
                                Some(lang_str)
                            }
                        }
                        pulldown_cmark::CodeBlockKind::Indented => None,
                    };
                }
                Tag::List(start) => {
                    list_stack.push(List {
                        start,
                        items: Vec::new(),
                    });
                }
                Tag::Item => {
                    item_stack.push(ListItem {
                        content: Vec::new(),
                        nested_lists: Vec::new(),
                    });
                }
                Tag::Strong => bold = true,
                Tag::Emphasis => italic = true,
                Tag::Strikethrough => strike = true,
                Tag::BlockQuote(_) => {
                    in_blockquote = true;
                    blockquote_content.clear();
                }
                Tag::Image {
                    dest_url, title, ..
                } => {
                    in_image = true;
                    image_url = dest_url.to_string();
                    image_title = title.to_string();
                    image_alt.clear();
                }
                Tag::Link {
                    dest_url, title, ..
                } => {
                    in_link = true;
                    link_url = Some(dest_url.to_string());
                    link_title = Some(title.to_string());
                    link_content.clear();
                }
                Tag::Table(_) => {
                    table_headers.clear();
                    table_rows.clear();
                    current_table_row.clear();
                }
                Tag::TableHead => {}
                Tag::TableRow => {
                    current_table_row.clear();
                }
                Tag::TableCell => {
                    in_table_cell = true;
                    current_cell_spans.clear();
                }
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Heading(_) => {
                    if let Some(level) = in_heading.take() {
                        elements.push(MarkdownElement::Heading {
                            level,
                            spans: mem::take(&mut current_spans),
                        });
                    }
                }
                TagEnd::Paragraph => {
                    if in_blockquote {
                        blockquote_content.extend(current_spans.drain(..).map(Inline::Span))
                    } else if let Some(item) = item_stack.last_mut() {
                        item.content
                            .extend(current_spans.drain(..).map(Inline::Span))
                    } else if in_paragraph {
                        in_paragraph = false;
                        current_content.extend(current_spans.drain(..).map(Inline::Span));
                        elements.push(MarkdownElement::Paragraph {
                            content: mem::take(&mut current_content),
                        });
                    }
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    elements.push(MarkdownElement::CodeBlock {
                        code: mem::take(&mut code_block_content),
                        language: code_block_language.take(),
                    });
                }
                TagEnd::List(_) => {
                    if let Some(list) = list_stack.pop() {
                        if let Some(item) = item_stack.last_mut() {
                            item.nested_lists.push(list);
                        } else {
                            elements.push(MarkdownElement::List(list));
                        }
                    }
                }
                TagEnd::Item => {
                    if let (Some(item), Some(list)) = (item_stack.pop(), list_stack.last_mut()) {
                        list.items.push(item);
                    }
                }
                TagEnd::Strong => bold = false,
                TagEnd::Emphasis => italic = false,
                TagEnd::Strikethrough => strike = false,
                TagEnd::BlockQuote(_) => {
                    in_blockquote = false;
                    elements.push(MarkdownElement::Blockquote {
                        content: mem::take(&mut blockquote_content),
                    });
                }
                TagEnd::Table => {
                    elements.push(MarkdownElement::Table {
                        headers: mem::take(&mut table_headers),
                        rows: mem::take(&mut table_rows),
                    });
                }
                TagEnd::TableHead => {
                    // TableHead contains cells directly (no TableRow), so save headers here
                    table_headers = mem::take(&mut current_table_row);
                }
                TagEnd::TableRow => {
                    // TableRow only appears in body rows, not in TableHead
                    table_rows.push(mem::take(&mut current_table_row));
                }
                TagEnd::TableCell => {
                    in_table_cell = false;
                    current_table_row.push(mem::take(&mut current_cell_spans));
                }
                TagEnd::Image => {
                    in_image = false;
                    let url = mem::take(&mut image_url);
                    let alt = if image_alt.is_empty() {
                        mem::take(&mut image_title)
                    } else {
                        mem::take(&mut image_alt)
                    };
                    if in_link {
                        link_content.push(Inline::Image { url, alt });
                    } else if in_blockquote {
                        blockquote_content.push(Inline::Image { url, alt });
                    } else if let Some(item) = item_stack.last_mut() {
                        item.content.push(Inline::Image { url, alt });
                    } else if in_paragraph {
                        current_content.extend(current_spans.drain(..).map(Inline::Span));
                        current_content.push(Inline::Image { url, alt });
                    } else {
                        elements.push(MarkdownElement::Image { url, alt });
                    }
                }
                TagEnd::Link => {
                    in_link = false;
                    if let Some(url) = link_url.take() {
                        let title = link_title.take();
                        let content = mem::take(&mut link_content);
                        if in_blockquote {
                            blockquote_content.push(Inline::Link {
                                url,
                                title: title.clone(),
                                content,
                            });
                        } else if let Some(item) = item_stack.last_mut() {
                            item.content.push(Inline::Link {
                                url,
                                title: title.clone(),
                                content,
                            });
                        } else if in_paragraph {
                            current_content.extend(current_spans.drain(..).map(Inline::Span));
                            current_content.push(Inline::Link {
                                url,
                                title: title.clone(),
                                content,
                            });
                        } else {
                            elements.push(MarkdownElement::Link {
                                url,
                                title,
                                content,
                            });
                        }
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_code_block {
                    code_block_content.push_str(text.trim());
                } else if in_image {
                    image_alt.push_str(&text);
                } else if in_table_cell {
                    let span = TextSpan {
                        text: text.to_string(),
                        bold,
                        italic,
                        code: false,
                        strike,
                        underline,
                    };
                    current_cell_spans.push(span);
                } else {
                    let span = TextSpan {
                        text: text.to_string(),
                        bold,
                        italic,
                        code: false,
                        strike,
                        underline,
                    };
                    if in_link {
                        link_content.push(Inline::Span(span));
                    } else if in_blockquote && !in_paragraph {
                        blockquote_content.push(Inline::Span(span));
                    } else if let Some(item) = item_stack.last_mut()
                        && !in_paragraph
                    {
                        item.content.push(Inline::Span(span));
                    } else {
                        current_spans.push(span);
                    }
                }
            }
            Event::Code(code) => {
                if in_image {
                    image_alt.push_str(&code);
                    continue;
                }
                let span = TextSpan {
                    text: code.to_string(),
                    bold,
                    italic,
                    code: true,
                    strike,
                    underline,
                };
                if in_table_cell {
                    current_cell_spans.push(span);
                } else if in_link {
                    link_content.push(Inline::Span(span));
                } else if in_blockquote {
                    blockquote_content.push(Inline::Span(span));
                } else if let Some(item) = item_stack.last_mut() {
                    item.content.push(Inline::Span(span));
                } else {
                    current_spans.push(span);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if in_image {
                    image_alt.push(' ');
                    continue;
                }
                let span = TextSpan::new(" ");
                if in_link {
                    link_content.push(Inline::Span(span));
                } else if in_blockquote {
                    blockquote_content.push(Inline::Span(span));
                } else if let Some(item) = item_stack.last_mut() {
                    item.content.push(Inline::Span(span));
                } else {
                    current_spans.push(span);
                }
            }
            Event::InlineHtml(html) if is_underline_tag(&html, false) => underline = true,
            Event::InlineHtml(html) if is_underline_tag(&html, true) => underline = false,
            Event::TaskListMarker(checked) => {
                let span = TextSpan::new(if checked { "☑ " } else { "☐ " });
                if let Some(item) = item_stack.last_mut() {
                    item.content.push(Inline::Span(span));
                } else {
                    current_spans.push(span);
                }
            }
            Event::InlineHtml(html) => {
                if in_paragraph && !in_link {
                    current_content.extend(current_spans.drain(..).map(Inline::Span));
                    current_content.push(Inline::Html(html.to_string()));
                }
            }
            Event::Rule => {
                elements.push(MarkdownElement::HorizontalRule);
            }
            _ => {}
        }
    }

    elements
}

/// Build a styled [Span] from a markdown text span.
fn styled_span(span: &TextSpan, text_color: Color, code_color: Color) -> Span<'static> {
    let mut styled = Span::new(span.text.clone());
    if span.bold {
        styled = styled.font_weight(FontWeight::BOLD);
    }
    if span.italic {
        styled = styled.font_slant(FontSlant::Italic);
    }
    // One decoration per span: struck wins.
    if span.strike {
        styled = styled.text_decoration(TextDecoration::LineThrough);
    } else if span.underline {
        styled = styled.text_decoration(TextDecoration::Underline);
    }
    if span.code {
        styled.ui_monospace_font().color(code_color)
    } else {
        styled.color(text_color)
    }
}

/// A run of text: plain, or selectable (each [SelectableText] holds an editor).
enum Text {
    Plain(Paragraph),
    Selectable(SelectableText),
}

impl Text {
    fn new(selectable: bool, font_size: f32) -> Self {
        if selectable {
            Self::Selectable(SelectableText::new().font_size(font_size))
        } else {
            Self::Plain(paragraph().font_size(font_size))
        }
    }

    fn span(self, span: impl Into<Span<'static>>) -> Self {
        match self {
            Self::Plain(text) => Self::Plain(text.span(span)),
            Self::Selectable(text) => Self::Selectable(text.span(span)),
        }
    }
}

impl KeyExt for Text {
    fn key_mut(&mut self) -> &mut DiffKey {
        match self {
            Self::Plain(text) => text.key_mut(),
            Self::Selectable(text) => text.key_mut(),
        }
    }
}

impl TextStyleExt for Text {
    fn text_style_data_mut(&mut self) -> &mut TextStyleData {
        match self {
            Self::Plain(text) => text.text_style_data_mut(),
            Self::Selectable(text) => text.text_style_data_mut(),
        }
    }
}

impl From<Text> for Element {
    fn from(text: Text) -> Self {
        match text {
            Text::Plain(text) => text.into(),
            Text::Selectable(text) => text.into(),
        }
    }
}

/// Render text spans as a paragraph element.
fn render_spans(
    spans: &[TextSpan],
    base_font_size: f32,
    text_color: Color,
    code_color: Color,
    selectable: bool,
) -> Text {
    spans
        .iter()
        .fold(Text::new(selectable, base_font_size), |text, span| {
            text.span(styled_span(span, text_color, code_color))
        })
}

/// Render a list and, recursively, the lists nested under its items.
fn render_list(
    list: &List,
    theme: &MarkdownViewerTheme,
    inline_element: Option<&Callback<String, Option<Element>>>,
    selectable: bool,
) -> Rect {
    rect()
        .vertical()
        .spacing(4.)
        .padding(Gaps::new(0., 0., 0., 20.))
        .children(list.items.iter().enumerate().map(|(item_idx, item)| {
            rect()
                .key(item_idx)
                .horizontal()
                .cross_align(Alignment::Start)
                .spacing(8.)
                .child(
                    label()
                        .text(match list.start {
                            Some(start) => format!("{}.", start + item_idx as u64),
                            None => "•".to_string(),
                        })
                        .font_size(theme.paragraph_size)
                        .color(theme.color),
                )
                .child(
                    rect()
                        .vertical()
                        .spacing(4.)
                        .child(render_content(
                            &item.content,
                            theme.paragraph_size,
                            theme.color,
                            theme.color_link,
                            theme.color_code,
                            inline_element,
                            selectable,
                        ))
                        .children(item.nested_lists.iter().map(|nested_list| {
                            render_list(nested_list, theme, inline_element, selectable)
                        })),
                )
        }))
}

#[cfg(feature = "remote-asset")]
fn render_image(url: &str, alt: &str) -> Result<Element, String> {
    let uri = url
        .parse::<Url>()
        .map_err(|_| format!("[Invalid image URL: {url}]"))?;
    Ok(ImageViewer::new(uri)
        .a11y_alt(alt)
        .aspect_ratio(AspectRatio::Fit)
        .into())
}

#[cfg(not(feature = "remote-asset"))]
fn render_image(_url: &str, alt: &str) -> Result<Element, String> {
    Err(format!("[Image: {alt}]"))
}

#[cfg(feature = "router")]
fn render_link(
    url: String,
    title: Option<String>,
    content: &[Inline],
    font_size: f32,
    link_color: Color,
    code_color: Color,
) -> Link {
    let tooltip = title
        .filter(|title| !title.is_empty())
        .map_or(LinkTooltip::Default, LinkTooltip::Custom);
    let content = content.iter().fold(
        paragraph().font_size(font_size),
        |paragraph, item| match item {
            Inline::Span(span) => paragraph.span(
                styled_span(span, link_color, code_color)
                    .text_decoration(TextDecoration::Underline),
            ),
            Inline::Image { url, alt } => match render_image(url, alt) {
                Ok(image) => paragraph.child(image),
                Err(fallback) => paragraph.span(Span::new(fallback).color(link_color)),
            },
            Inline::Link { .. } | Inline::Html(_) => paragraph,
        },
    );

    Link::new(url).tooltip(tooltip).child(content)
}

/// Render a paragraph's content, flowing inline links (colored with `link_color`) and images
/// between the text.
fn render_content(
    content: &[Inline],
    base_font_size: f32,
    text_color: Color,
    link_color: Color,
    code_color: Color,
    inline_element: Option<&Callback<String, Option<Element>>>,
    selectable: bool,
) -> Text {
    if !selectable {
        return Text::Plain(render_plain_content(
            content,
            base_font_size,
            text_color,
            link_color,
            code_color,
            inline_element,
        ));
    }
    let mut result = SelectableText::new().font_size(base_font_size);
    for item in content {
        result = match item {
            Inline::Span(span) => result.span(styled_span(span, text_color, code_color)),
            Inline::Image { url, alt } => match render_image(url, alt) {
                Ok(image) => result.child(image),
                Err(fallback) => result.span(Span::new(fallback).color(text_color)),
            },
            Inline::Html(raw) => {
                match inline_element.and_then(|handler| handler.call(raw.clone())) {
                    Some(element) => result.child(element),
                    None => result.span(Span::new(raw.clone()).color(text_color)),
                }
            }
            #[cfg(feature = "router")]
            Inline::Link {
                url,
                title,
                content,
            } => result.child(render_link(
                url.clone(),
                title.clone(),
                content,
                base_font_size,
                link_color,
                code_color,
            )),
            #[cfg(not(feature = "router"))]
            Inline::Link { content, .. } => content.iter().fold(result, |text, item| match item {
                Inline::Span(span) => text.span(styled_span(span, link_color, code_color)),
                Inline::Image { url, alt } => match render_image(url, alt) {
                    Ok(image) => text.child(image),
                    Err(fallback) => text.span(Span::new(fallback).color(text_color)),
                },
                _ => text,
            }),
        };
    }
    Text::Selectable(result)
}

/// [render_content] for text that isn't selectable.
///
/// A link's text is spans of the paragraph itself, underlined, so it wraps with the text around
/// it (an inline element only gets the width the text leaves it, none in a paragraph sized to
/// its content); a press on the paragraph opens the link under it.
fn render_plain_content(
    content: &[Inline],
    base_font_size: f32,
    text_color: Color,
    link_color: Color,
    code_color: Color,
    inline_element: Option<&Callback<String, Option<Element>>>,
) -> Paragraph {
    let mut result = paragraph().font_size(base_font_size);
    // Ranges as Skia indexes the text: UTF-16 units, one per inline element.
    let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let len = std::cell::Cell::new(0);
    let push = |result: Paragraph, item: &Inline, color: Color, underline: bool| match item {
        Inline::Span(span) => {
            len.set(len.get() + span.text.encode_utf16().count());
            let styled = styled_span(span, color, code_color);
            result.span(if underline {
                styled.text_decoration(TextDecoration::Underline)
            } else {
                styled
            })
        }
        Inline::Image { url, alt } => match render_image(url, alt) {
            Ok(image) => {
                len.set(len.get() + 1);
                result.child(image)
            }
            Err(fallback) => {
                len.set(len.get() + fallback.encode_utf16().count());
                result.span(Span::new(fallback).color(text_color))
            }
        },
        Inline::Html(raw) => match inline_element.and_then(|handler| handler.call(raw.clone())) {
            Some(element) => {
                len.set(len.get() + 1);
                result.child(element)
            }
            None => {
                len.set(len.get() + raw.encode_utf16().count());
                result.span(Span::new(raw.clone()).color(color))
            }
        },
        Inline::Link { .. } => result,
    };
    for item in content {
        result = match item {
            Inline::Link { url, content, .. } => {
                let start = len.get();
                for inner in content {
                    result = push(result, inner, link_color, true);
                }
                links.push((start..len.get(), url.clone()));
                result
            }
            item => push(result, item, text_color, false),
        };
    }
    if links.is_empty() {
        return result;
    }
    let holder = ParagraphHolder::default();
    result
        .holder(holder.clone())
        .on_press(move |e: freya_core::prelude::Event<PressEventData>| {
            let location = match &*e {
                PressEventData::Mouse(mouse) => mouse.element_location,
                PressEventData::Touch(touch) => touch.element_location,
                _ => return,
            };
            let location = holder.visible_location(location);
            let url = {
                let inner = holder.0.borrow();
                let Some(inner) = inner.as_ref() else {
                    return;
                };
                let (x, y) = (location * inner.scale_factor).to_tuple();
                let (x, y) = (x as f32, y as f32);
                links.iter().find_map(|(range, url)| {
                    inner
                        .paragraph
                        .get_rects_for_range(
                            range.clone(),
                            freya_engine::prelude::RectHeightStyle::Max,
                            freya_engine::prelude::RectWidthStyle::Tight,
                        )
                        .iter()
                        .any(|r| {
                            (r.rect.left..=r.rect.right).contains(&x)
                                && (r.rect.top..=r.rect.bottom).contains(&y)
                        })
                        .then(|| url.clone())
                })
            };
            if let Some(url) = url {
                e.stop_propagation();
                open_link(url);
            }
        })
}

/// Opens a link's URL: in the browser, or (with the router) the route it names.
fn open_link(url: String) {
    #[cfg(feature = "router")]
    {
        use freya_router::prelude::{
            NavigationTarget,
            RouterContext,
        };
        let target: NavigationTarget = url.as_str().into();
        match target {
            NavigationTarget::External(url) => Platform::get().open_url(url),
            to => {
                RouterContext::get().push(to);
            }
        }
    }
    #[cfg(not(feature = "router"))]
    Platform::get().open_url(url);
}

impl Component for MarkdownViewer {
    fn render(&self) -> impl IntoElement {
        let elements = parse_markdown(&self.content);

        let theme = get_theme_or_default!(
            &self.theme,
            MarkdownViewerThemePreference,
            "markdown_viewer",
            markdown_theme_preference
        );
        let MarkdownViewerTheme {
            color,
            color_link,
            #[cfg(not(feature = "code-editor"))]
            background_code,
            color_code,
            background_blockquote,
            border_blockquote,
            background_divider,
            heading_h1,
            heading_h2,
            heading_h3,
            heading_h4,
            heading_h5,
            heading_h6,
            paragraph_size,
            code_font_size,
            table_font_size,
            ..
        } = theme;

        let selectable = self.selectable;
        let mut container = rect().vertical().layout(self.layout.clone()).spacing(12.);

        for (idx, element) in elements.into_iter().enumerate() {
            let child: Element = match element {
                MarkdownElement::Heading { level, spans } => {
                    let font_size = match level {
                        HeadingLevel::H1 => heading_h1,
                        HeadingLevel::H2 => heading_h2,
                        HeadingLevel::H3 => heading_h3,
                        HeadingLevel::H4 => heading_h4,
                        HeadingLevel::H5 => heading_h5,
                        HeadingLevel::H6 => heading_h6,
                    };
                    render_spans(&spans, font_size, color, color_code, selectable)
                        .font_weight(FontWeight::BOLD)
                        .key(idx)
                        .into()
                }
                MarkdownElement::Paragraph { content } => render_content(
                    &content,
                    paragraph_size,
                    color,
                    color_link,
                    color_code,
                    self.inline_element.as_ref(),
                    selectable,
                )
                .key(idx)
                .into(),
                MarkdownElement::CodeBlock {
                    code,
                    #[cfg(feature = "code-editor")]
                    language,
                    #[cfg(not(feature = "code-editor"))]
                        language: _,
                } => {
                    #[cfg(feature = "code-editor")]
                    let element = CodeBlockEditor::new(
                        move || Cow::Owned(code.clone()),
                        language,
                        self.language_resolver.clone(),
                        code_font_size,
                        self.code_editor_font_family.clone(),
                    )
                    .key(idx)
                    .into();

                    #[cfg(not(feature = "code-editor"))]
                    let element = rect()
                        .key(idx)
                        .width(Size::fill())
                        .background(background_code)
                        .corner_radius(6.)
                        .padding(theme.code_block_padding)
                        .child(
                            Text::new(selectable, code_font_size)
                                .span(code)
                                .font_family(self.code_editor_font_family.clone())
                                .font_size(code_font_size)
                                .color(color_code),
                        )
                        .into();

                    element
                }
                MarkdownElement::List(list) => {
                    render_list(&list, &theme, self.inline_element.as_ref(), selectable)
                        .key(idx)
                        .into()
                }
                MarkdownElement::Image { url, alt } => rect()
                    .key(idx)
                    .child(match render_image(&url, &alt) {
                        Ok(image) => image,
                        Err(fallback) => Text::new(selectable, paragraph_size)
                            .color(color)
                            .span(fallback)
                            .into(),
                    })
                    .into(),
                #[cfg(feature = "router")]
                MarkdownElement::Link {
                    url,
                    title,
                    content,
                } => render_link(url, title, &content, paragraph_size, color_link, color_code)
                    .key(idx)
                    .into(),
                #[cfg(not(feature = "router"))]
                MarkdownElement::Link { content, .. } => render_content(
                    &content,
                    paragraph_size,
                    color,
                    color_link,
                    color_code,
                    self.inline_element.as_ref(),
                    selectable,
                )
                .key(idx)
                .into(),
                MarkdownElement::Blockquote { content } => rect()
                    .key(idx)
                    .width(Size::fill())
                    .padding(theme.blockquote_padding)
                    .border(
                        Border::new()
                            .width(4.)
                            .fill(border_blockquote)
                            .alignment(BorderAlignment::Inner),
                    )
                    .background(background_blockquote)
                    .child(
                        render_content(
                            &content,
                            paragraph_size,
                            color,
                            color_link,
                            color_code,
                            self.inline_element.as_ref(),
                            selectable,
                        )
                        .font_slant(FontSlant::Italic),
                    )
                    .into(),
                MarkdownElement::HorizontalRule => rect()
                    .key(idx)
                    .width(Size::fill())
                    .height(Size::px(1.))
                    .background(background_divider)
                    .into(),
                MarkdownElement::Table { headers, rows } => {
                    let header_row = TableRow::new().children(headers.iter().map(|header_spans| {
                        render_spans(header_spans, table_font_size, color, color_code, selectable)
                            .font_weight(FontWeight::BOLD)
                    }));

                    let body_rows = rows.into_iter().enumerate().map(|(row_idx, row)| {
                        TableRow::new()
                            .key(row_idx)
                            .children(row.iter().map(|cell_spans| {
                                render_spans(
                                    cell_spans,
                                    table_font_size,
                                    color,
                                    color_code,
                                    selectable,
                                )
                            }))
                    });

                    Table::new()
                        .key(idx)
                        .child(header_row)
                        .children(body_rows)
                        .into()
                }
            };

            container = container.child(child);
        }

        container
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
