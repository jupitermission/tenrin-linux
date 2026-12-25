#pragma once
#include <QTextDocument>

namespace Markdown {
QString serialise(const QTextDocument &document);
void load(QTextDocument &document, const QString &text);
bool canReplaceOriginal(const QTextDocument &document, const QByteArray &original);

// Called before the editor inserts a typed character. Returns the new cursor
// position, or -1 when the regular text editor should handle the keystroke.
int transform(QTextDocument &document, int position, const QString &key);
int formatSelection(QTextDocument &document, int start, int end, const QString &kind);
}
