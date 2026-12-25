#include "fileio.h"
#include "markdown.h"

#include <QFile>
#include <QTemporaryDir>
#include <QTextCursor>
#include <QTextBlock>
#include <QTextBlockFormat>
#include <QtTest>

class Check : public QObject
{
    Q_OBJECT
private slots:
    void createsWithoutOverwriting()
    {
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        const QString path = temp.filePath("page.md");
        QVERIFY(WriteFile::save(path, "original\n").isEmpty());
        QVERIFY(!WriteFile::save(path, "replacement\n").isEmpty());
        QCOMPARE(WriteFile::read(path).bytes, QByteArray("original\n"));
    }

    void preservesExternalEdits()
    {
        QTemporaryDir temp;
        const QString path = temp.filePath("page.md");
        QVERIFY(WriteFile::save(path, "original\n").isEmpty());
        QVERIFY(WriteFile::save(path, "elsewhere\n", QByteArray("original\n")).isEmpty());
        QVERIFY(!WriteFile::save(path, "stale edit\n", QByteArray("original\n")).isEmpty());
        QCOMPARE(WriteFile::read(path).bytes, QByteArray("elsewhere\n"));
    }

    void rejectsInvalidUtf8()
    {
        QTemporaryDir temp;
        const QString path = temp.filePath("bad.md");
        QFile bad(path);
        QVERIFY(bad.open(QIODevice::WriteOnly));
        QCOMPARE(bad.write(QByteArray::fromHex("fffe")), 2);
        bad.close();
        QVERIFY(!WriteFile::read(path).ok());
    }

    void rejectsIncompleteUtf8AndNul()
    {
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        const QString path = temp.filePath("invalid.md");
        for (const auto &bytes : {QByteArray::fromHex("61e282"), QByteArray::fromHex("610062")}) {
            QFile file(path);
            QVERIFY(file.open(QIODevice::WriteOnly));
            QCOMPARE(file.write(bytes), bytes.size());
            file.close();
            QVERIFY(!WriteFile::read(path).ok());
        }
    }

    void openingClearsHistory()
    {
        QTextDocument document;
        QTextCursor(&document).insertText("previous document");
        Markdown::load(document, "second document");
        QVERIFY(!document.isUndoAvailable());
        QVERIFY(!document.isRedoAvailable());
    }

    void preservesNestedFormatting()
    {
        QTextDocument document;
        document.setPlainText("**quiet*");
        QCOMPARE(Markdown::formatSelection(document, 2, 4, "italic"), 4);
        QCOMPARE(Markdown::transform(document, 8, "*"), 5);
        QTextCursor cursor(&document);
        cursor.setPosition(1);
        QVERIFY(cursor.charFormat().fontItalic());
        cursor.setPosition(5);
        QVERIFY(!cursor.charFormat().fontItalic());
        document.undo();
        QCOMPARE(document.toPlainText(), QString("**quiet*"));
    }

    void refusesLossyOverwrite()
    {
        QTextDocument document;
        const QByteArray original("---\ncustom: metadata\n---\n\n<div>HTML</div>\n");
        Markdown::load(document, QString::fromUtf8(original));
        QVERIFY(!Markdown::canReplaceOriginal(document, original));
        QVERIFY(!document.isModified());
    }

    void importsHeadingAndBold()
    {
        QTextDocument document;
        Markdown::load(document, "# Writing\n\nA **quiet** page.\n");
        QCOMPARE(document.firstBlock().blockFormat().headingLevel(), 1);
        QVERIFY(document.toPlainText().contains("A quiet page."));
        QVERIFY(Markdown::serialise(document).contains("**quiet**"));
    }

    void typingHeading()
    {
        QTextDocument document;
        document.setPlainText("#");
        QCOMPARE(Markdown::transform(document, 1, " "), 0);
        QCOMPARE(document.firstBlock().blockFormat().headingLevel(), 1);
        QVERIFY(document.toPlainText().isEmpty());
        QVERIFY(Markdown::transform(document, 0, "\n") >= 0);
        QCOMPARE(document.lastBlock().blockFormat().headingLevel(), 0);
    }

    void typingBold()
    {
        QTextDocument document;
        document.setPlainText("**quiet*");
        QCOMPARE(Markdown::transform(document, 8, "*"), 5);
        QCOMPARE(document.toPlainText(), QString("quiet"));
        QVERIFY(Markdown::serialise(document).contains("**quiet**"));
        document.undo();
        QCOMPARE(document.toPlainText(), QString("**quiet*"));
    }

    void literalWhitespace()
    {
        QTextDocument document;
        for (const QString &before : QStringList{"2 * 3 ", "* word", "*word ", "**word *", "~~ word~"}) {
            document.setPlainText(before);
            const QString key = before.startsWith('~') ? "~" : "*";
            QCOMPARE(Markdown::transform(document, before.size(), key), -1);
            QCOMPARE(document.toPlainText(), before);
        }
    }

    void literalMidLine()
    {
        QTextDocument document;
        document.setPlainText("# other");
        QCOMPARE(Markdown::transform(document, 1, " "), -1);
        QCOMPARE(document.toPlainText(), QString("# other"));
    }

    void selectionFormatting()
    {
        QTextDocument document;
        document.setPlainText("hello world");
        QCOMPARE(Markdown::formatSelection(document, 0, 5, "bold"), 5);
        QCOMPARE(document.toPlainText(), QString("hello world"));
        QVERIFY(Markdown::serialise(document).contains("**hello**"));
    }
};
QTEST_MAIN(Check)
#include "check.moc"
