// The look every Tenrin app draws with: live colour tokens written by
// Noctalia's active theme template (~/.local/share/tenrin/current/theme/tenrin-ui.json),
// falling back to the Matte Black theme if the file is not present yet, plus
// the person's appearance settings (~/.local/state/tenrin/appearance):
//   reduce_motion=no     yes: nothing moves just to help the eye follow
//   text_size=16         9, 10, 11, 12, 14, 16 or 20
#pragma once

#include <QColor>
#include <QFileSystemWatcher>
#include <QHash>
#include <QObject>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

class Look : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QString mode READ mode NOTIFY changed)
    Q_PROPERTY(bool reduceMotion READ reduceMotion NOTIFY changed)

    // Semantic colour roles from Noctalia's active theme.
    Q_PROPERTY(QColor field READ field NOTIFY changed)
    Q_PROPERTY(QColor surfaceLow READ surfaceLow NOTIFY changed)
    Q_PROPERTY(QColor window READ window NOTIFY changed)
    Q_PROPERTY(QColor raised READ raised NOTIFY changed)
    Q_PROPERTY(QColor selection READ selection NOTIFY changed)
    Q_PROPERTY(QColor foreground READ foreground NOTIFY changed)
    Q_PROPERTY(QColor secondary READ secondary NOTIFY changed)
    Q_PROPERTY(QColor boundary READ boundary NOTIFY changed)
    Q_PROPERTY(QColor focus READ focus NOTIFY changed)
    Q_PROPERTY(QColor error READ error NOTIFY changed)
    Q_PROPERTY(QColor success READ success NOTIFY changed)
    Q_PROPERTY(QColor warning READ warning NOTIFY changed)
    Q_PROPERTY(QColor link READ link NOTIFY changed)
    Q_PROPERTY(QColor inUse READ inUse NOTIFY changed)
    Q_PROPERTY(QColor textSelection READ textSelection NOTIFY changed)
    Q_PROPERTY(QColor textSelectionText READ textSelectionText NOTIFY changed)
    Q_PROPERTY(QVariantList accents READ accents NOTIFY changed)

    // Type: JetBrains Mono for UI/chrome (matching Flea & Noctalia) and Inter for long-form prose.
    Q_PROPERTY(QString uiFont READ uiFont CONSTANT)
    Q_PROPERTY(QString monoFont READ monoFont CONSTANT)
    Q_PROPERTY(QString proseFont READ proseFont CONSTANT)
    Q_PROPERTY(int metaSize READ metaSize NOTIFY changed)
    Q_PROPERTY(int metaLine READ metaLine NOTIFY changed)
    Q_PROPERTY(int labelSize READ labelSize NOTIFY changed)
    Q_PROPERTY(int labelLine READ labelLine NOTIFY changed)
    Q_PROPERTY(int bodySize READ bodySize NOTIFY changed)
    Q_PROPERTY(int bodyLine READ bodyLine NOTIFY changed)
    Q_PROPERTY(int subheadingSize READ subheadingSize NOTIFY changed)
    Q_PROPERTY(int subheadingLine READ subheadingLine NOTIFY changed)
    Q_PROPERTY(int headingSize READ headingSize NOTIFY changed)
    Q_PROPERTY(int headingLine READ headingLine NOTIFY changed)

public:
    explicit Look(QObject *parent = nullptr);

    QString mode() const { return m_mode; }
    bool reduceMotion() const { return m_reduceMotion; }

    QColor field() const { return m_field; }
    QColor surfaceLow() const { return m_surfaceLow; }
    QColor window() const { return m_window; }
    QColor raised() const { return m_raised; }
    QColor selection() const { return m_selection; }
    QColor foreground() const { return m_foreground; }
    QColor secondary() const { return m_secondary; }
    QColor boundary() const { return m_boundary; }
    QColor focus() const { return m_focus; }
    QColor error() const { return m_error; }
    QColor success() const { return m_success; }
    QColor warning() const { return m_warning; }
    QColor link() const { return m_link; }
    QColor inUse() const { return m_inUse; }
    QColor textSelection() const { return m_textSelection; }
    QColor textSelectionText() const { return m_textSelectionText; }
    QVariantList accents() const { return m_accents; }

    // Every size keeps its proportion to ordinary text, 14 to start with.
    int metaSize() const { return sized(12); }
    int metaLine() const { return sized(16); }
    int labelSize() const { return sized(14); }
    int labelLine() const { return sized(20); }
    int bodySize() const { return sized(16); }
    int bodyLine() const { return sized(24); }
    int subheadingSize() const { return sized(20); }
    int subheadingLine() const { return sized(28); }
    int headingSize() const { return sized(28); }
    int headingLine() const { return sized(36); }

    QString uiFont() const { return QStringLiteral("JetBrains Mono"); }
    QString monoFont() const { return QStringLiteral("JetBrains Mono"); }
    QString proseFont() const { return QStringLiteral("Inter"); }

    // A Lucide icon, Lucide's own file unchanged, drawn in a role's colour:
    // Lucide draws in `currentColor`, which this fills in.
    Q_INVOKABLE QString icon(const QString &name, const QColor &colour) const;

signals:
    void changed();

private:
    int sized(int px) const { return qRound(px * m_textSize / 14.0); }
    void reload();
    void watch();

    QString m_mode = QStringLiteral("dark");
    bool m_reduceMotion = false;
    int m_textSize = 16;

    // The Matte Black theme (used if tenrin-ui.json has not been rendered yet).
    QColor m_field = QColor(QStringLiteral("#141414"));
    QColor m_surfaceLow = QColor(QStringLiteral("#181818"));
    QColor m_window = QColor(QStringLiteral("#121212"));
    QColor m_raised = QColor(QStringLiteral("#1e1e1e"));
    QColor m_selection = QColor(QStringLiteral("#1f3644"));
    QColor m_foreground = QColor(QStringLiteral("#e0e0e0"));
    QColor m_secondary = QColor(QStringLiteral("#a0a0a0"));
    QColor m_boundary = QColor(QStringLiteral("#333333"));
    QColor m_focus = QColor(QStringLiteral("#e68e0d"));
    QColor m_error = QColor(QStringLiteral("#e57373"));
    QColor m_success = QColor(QStringLiteral("#8fae6b"));
    QColor m_warning = QColor(QStringLiteral("#ffc107"));
    QColor m_link = QColor(QStringLiteral("#e68e0d"));
    QColor m_inUse = QColor(QStringLiteral("#e68e0d"));
    QColor m_textSelection = QColor(QStringLiteral("#513710"));
    QColor m_textSelectionText = QColor(QStringLiteral("#e0e0e0"));
    QVariantList m_accents;

    QString m_themePath;
    QString m_settingsPath;
    QFileSystemWatcher m_watcher;
    mutable QHash<QString, QString> m_icons;
};
