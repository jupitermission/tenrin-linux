// A single row shown in Tenrin Command Bar.
#pragma once

#include <QJsonObject>
#include <QString>
#include <QVariantMap>

struct Result {
    QString id;               // stable key for frecency / deduplication
    QString title;            // primary label shown on the row
    QString subtitle;         // secondary context (path, exec, hint, detail)
    QString category;         // short tag on the right ("App", "Calc", "Window", ...)
    QString icon;             // Lucide icon name (empty if glyph is used)
    QString glyph;            // optional emoji / symbol / colour swatch text
    QString swatchColor;      // optional "#rrggbb" preview square
    QString actionKind;       // "desktop", "command", "copy", "type", "url", "url-copy",
                              // "window", "file", "folder", "kill", "clipboard", "ai",
                              // "query", "theme"
    QString actionPayload;    // primary action argument
    QString secondaryPayload; // Shift+Enter action (e.g. parent folder, SIGKILL, alt copy)
    QString completeText;     // Tab-completion text (e.g. directory path)
    QString enterLabel;       // footer hint for Enter ("Open", "Copy", "Switch", "Run"...)
    QString shiftEnterLabel;  // optional footer hint for Shift+Enter
    int score = 0;            // higher ranks first

    QVariantMap toVariantMap() const
    {
        return {
            {QStringLiteral("id"), id},
            {QStringLiteral("title"), title},
            {QStringLiteral("subtitle"), subtitle},
            {QStringLiteral("category"), category},
            {QStringLiteral("icon"), icon},
            {QStringLiteral("glyph"), glyph},
            {QStringLiteral("swatchColor"), swatchColor},
            {QStringLiteral("actionKind"), actionKind},
            {QStringLiteral("actionPayload"), actionPayload},
            {QStringLiteral("secondaryPayload"), secondaryPayload},
            {QStringLiteral("completeText"), completeText},
            {QStringLiteral("enterLabel"), enterLabel},
            {QStringLiteral("shiftEnterLabel"), shiftEnterLabel},
            {QStringLiteral("score"), score},
        };
    }

    QJsonObject toJsonObject() const
    {
        return {
            {QStringLiteral("id"), id},
            {QStringLiteral("title"), title},
            {QStringLiteral("subtitle"), subtitle},
            {QStringLiteral("category"), category},
            {QStringLiteral("actionKind"), actionKind},
            {QStringLiteral("actionPayload"), actionPayload},
            {QStringLiteral("score"), score},
        };
    }
};
