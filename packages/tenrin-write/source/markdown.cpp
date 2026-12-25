#include "markdown.h"

#include <QFont>
#include <QRegularExpression>
#include <QTextBlock>
#include <QTextBlockFormat>
#include <QTextCharFormat>
#include <QTextCursor>
#include <QTextListFormat>

QString Markdown::serialise(const QTextDocument &document)
{
    return document.toMarkdown(QTextDocument::MarkdownDialectGitHub);
}

void Markdown::load(QTextDocument &document, const QString &text)
{
    // Embedded HTML is deliberately not executed/interpreted in this slice.
    QTextDocument::MarkdownFeatures features = QTextDocument::MarkdownDialectGitHub;
    features |= QTextDocument::MarkdownNoHTML;
    document.setMarkdown(text, features);
    document.clearUndoRedoStacks();
    document.setModified(false);
}

bool Markdown::canReplaceOriginal(const QTextDocument &document, const QByteArray &original)
{
    // A conservative byte comparison: Qt may normalise spacing or markup, or
    // discard unsupported extensions. Never replace such an original in place.
    return serialise(document).toUtf8() == original;
}

namespace {
QTextCharFormat style(const QString &kind, const QTextCharFormat &base)
{
    QTextCharFormat format;
    if (kind == QStringLiteral("bold"))
        format.setFontWeight(base.fontWeight() >= QFont::Bold ? QFont::Normal : QFont::Bold);
    else if (kind == QStringLiteral("italic"))
        format.setFontItalic(!base.fontItalic());
    else if (kind == QStringLiteral("strike"))
        format.setFontStrikeOut(!base.fontStrikeOut());
    else if (kind == QStringLiteral("code")) {
        format.setFontFamilies({QStringLiteral("JetBrains Mono")});
        format.setFontFixedPitch(true);
    }
    return format;
}
}

int Markdown::formatSelection(QTextDocument &document, int start, int end, const QString &kind)
{
    if (start < 0 || end <= start || end >= document.characterCount())
        return -1;
    QTextCursor cursor(&document);
    cursor.setPosition(start);
    cursor.setPosition(end, QTextCursor::KeepAnchor);
    const QTextCharFormat updated = style(kind, cursor.charFormat());
    if (updated.isEmpty())
        return -1;
    cursor.mergeCharFormat(updated);
    return end;
}

int Markdown::transform(QTextDocument &document, int position, const QString &key)
{
    if (key != QStringLiteral(" ") && key != QStringLiteral("\n")
        && key != QStringLiteral("*") && key != QStringLiteral("~") && key != QStringLiteral("`"))
        return -1;
    if (position < 0 || position >= document.characterCount())
        return -1;
    QTextCursor cursor(&document);
    cursor.setPosition(position);
    const QTextBlock block = cursor.block();
    const int offset = position - block.position();
    if (offset != block.length() - 1 || block.blockFormat().hasProperty(QTextFormat::BlockCodeLanguage))
        return -1; // Don't reinterpret syntax in the middle of an existing line.
    const QString before = block.text();

    if (key == QStringLiteral(" ") && !cursor.currentList()
        && block.blockFormat().headingLevel() == 0) {
        static const QRegularExpression heading(QStringLiteral("^#{1,6}$"));
        if (heading.match(before).hasMatch()) {
            const int level = before.size();
            cursor.beginEditBlock();
            cursor.movePosition(QTextCursor::StartOfBlock, QTextCursor::KeepAnchor);
            cursor.removeSelectedText();
            QTextBlockFormat layout = cursor.blockFormat();
            layout.setHeadingLevel(level);
            cursor.setBlockFormat(layout);
            QTextCharFormat type;
            type.setFontWeight(QFont::DemiBold);
            type.setProperty(QTextFormat::FontSizeAdjustment, qMax(0, 3 - level));
            cursor.setBlockCharFormat(type);
            cursor.endEditBlock();
            return cursor.position();
        }
        if (before == QStringLiteral("-") || before == QStringLiteral("1.")) {
            cursor.beginEditBlock();
            cursor.movePosition(QTextCursor::StartOfBlock, QTextCursor::KeepAnchor);
            cursor.removeSelectedText();
            QTextListFormat list;
            list.setStyle(before == QStringLiteral("-") ? QTextListFormat::ListDisc
                                                       : QTextListFormat::ListDecimal);
            list.setIndent(1);
            cursor.createList(list);
            cursor.endEditBlock();
            return cursor.position();
        }
    }

    if (key == QStringLiteral("\n") && block.blockFormat().headingLevel() != 0) {
        cursor.beginEditBlock();
        cursor.insertBlock(QTextBlockFormat(), QTextCharFormat());
        cursor.endEditBlock();
        return cursor.position();
    }

    struct Rule { QString trigger; QRegularExpression expression; QString kind; };
    static const QList<Rule> rules{
        {QStringLiteral("*"), QRegularExpression(QStringLiteral("(?<!\\*)\\*\\*([^*]+)\\*$")), QStringLiteral("bold")},
        {QStringLiteral("*"), QRegularExpression(QStringLiteral("(?<!\\*)\\*([^*]+)$")), QStringLiteral("italic")},
        {QStringLiteral("~"), QRegularExpression(QStringLiteral("(?<!~)~~([^~]+)~$")), QStringLiteral("strike")},
        {QStringLiteral("`"), QRegularExpression(QStringLiteral("(?<!`)`([^`]+)$")), QStringLiteral("code")}
    };
    for (const Rule &rule : rules) {
        if (key != rule.trigger)
            continue;
        const auto match = rule.expression.match(before);
        const auto inner = match.capturedView(1);
        if (inner.isEmpty() || inner.front().isSpace() || inner.back().isSpace())
            continue;
        // An escaped marker is literal text, not a formatting request.
        int escapeCount = 0;
        for (int i = match.capturedStart() - 1; i >= 0 && before.at(i) == QChar(u'\\'); --i)
            ++escapeCount;
        if (escapeCount % 2 != 0)
            continue;
        QTextCharFormat base = cursor.charFormat();
        // Apply rather than toggle to convert explicit markup.
        QTextCharFormat formatted;
        if (rule.kind == QStringLiteral("bold"))
            formatted.setFontWeight(QFont::Bold);
        else if (rule.kind == QStringLiteral("italic"))
            formatted.setFontItalic(true);
        else if (rule.kind == QStringLiteral("strike"))
            formatted.setFontStrikeOut(true);
        else
            formatted.merge(style(rule.kind, base));

        cursor.beginEditBlock();
        // Remove only the delimiters so links and nested spans survive.
        const int start = block.position() + match.capturedStart();
        const int content = block.position() + match.capturedStart(1);
        cursor.setPosition(block.position() + match.capturedEnd(1), QTextCursor::KeepAnchor);
        cursor.removeSelectedText();
        cursor.setPosition(start);
        cursor.setPosition(content, QTextCursor::KeepAnchor);
        cursor.removeSelectedText();
        cursor.setPosition(start + match.capturedLength(1), QTextCursor::KeepAnchor);
        cursor.mergeCharFormat(formatted);
        cursor.clearSelection();
        cursor.endEditBlock();
        return cursor.position();
    }
    return -1;
}
