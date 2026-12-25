#include "emoji.h"
#include "fuzzy.h"

#include <algorithm>

namespace Emoji {

namespace {

struct Entry {
    const char *glyph;
    const char *name;
    const char *keywords;
};

constexpr Entry kEntries[] = {
    // Popular & reactions
    {"🔥", "fire", "flame hot lit burn"},
    {"✨", "sparkles", "magic stars shiny clean"},
    {"✅", "check mark", "done yes ok tick pass"},
    {"❌", "cross mark", "no fail cancel x error"},
    {"⚡", "lightning", "fast bolt zap power energy"},
    {"🚀", "rocket", "launch ship deploy fast space"},
    {"💡", "light bulb", "idea tip bright"},
    {"🎉", "party popper", "celebrate tada hooray"},
    {"❤️", "red heart", "love like"},
    {"👍", "thumbs up", "yes ok approve good +1"},
    {"👎", "thumbs down", "no bad -1"},
    {"🙏", "folded hands", "thanks please pray"},
    {"👏", "clapping hands", "bravo applause"},
    {"👀", "eyes", "look watch review"},
    {"🤔", "thinking", "hmm wonder question"},
    {"😂", "tears of joy", "laugh lol haha"},
    {"😊", "smiling", "happy warm blush"},
    {"😎", "sunglasses", "cool chill"},
    {"🥳", "partying face", "celebrate birthday"},
    {"😅", "sweat smile", "phew relief"},
    {"😭", "crying", "sad tears"},
    {"🤯", "mind blown", "wow shocked"},
    {"🫡", "saluting", "yes sir aye"},
    {"🤝", "handshake", "deal agree partner"},
    {"💯", "hundred", "100 perfect score"},

    // Work, tech & dev
    {"💻", "laptop", "computer code dev thinkpad"},
    {"🖥️", "desktop computer", "screen monitor"},
    {"⌨️", "keyboard", "type keys"},
    {"🐛", "bug", "debug issue insect"},
    {"🔧", "wrench", "fix tool repair"},
    {"⚙️", "gear", "settings config"},
    {"🔒", "locked", "security private padlock"},
    {"🔓", "unlocked", "open padlock"},
    {"🔑", "key", "password ssh auth"},
    {"📦", "package", "box release ship"},
    {"📁", "folder", "directory files"},
    {"📄", "page", "document file"},
    {"📝", "memo", "note write edit"},
    {"📌", "pushpin", "pin bookmark"},
    {"🔗", "link", "url chain"},
    {"🔍", "magnifying glass", "search find"},
    {"📊", "bar chart", "stats data graph"},
    {"🧪", "test tube", "experiment test lab"},
    {"🛡️", "shield", "security protect"},
    {"📡", "satellite", "radio signal network"},
    {"🌐", "globe", "web internet world"},
    {"⏰", "alarm clock", "time reminder"},
    {"📅", "calendar", "date schedule"},
    {"🗑️", "wastebasket", "trash delete bin"},
    {"📋", "clipboard", "copy paste"},

    // Status & alerts
    {"⚠️", "warning", "caution alert"},
    {"🚨", "siren", "emergency alarm"},
    {"ℹ️", "information", "info help"},
    {"❓", "question", "help ask"},
    {"❗", "exclamation", "important bang"},
    {"🟢", "green circle", "ok online active"},
    {"🟡", "yellow circle", "warn pending"},
    {"🔴", "red circle", "error offline stop"},
    {"🔵", "blue circle", "info dot"},
    {"⚪", "white circle", "dot"},
    {"⚫", "black circle", "dot"},

    // Everyday & nature
    {"☕", "coffee", "tea cup mug break"},
    {"🍵", "tea", "matcha green cup"},
    {"🎵", "musical note", "music audio song"},
    {"🎧", "headphones", "radio audio listen"},
    {"📷", "camera", "photo picture"},
    {"🎬", "clapper board", "video film"},
    {"📚", "books", "docs read library"},
    {"🏠", "house", "home"},
    {"🌙", "crescent moon", "night dark sleep"},
    {"☀️", "sun", "light day bright"},
    {"🌧️", "rain", "weather cloud"},
    {"❄️", "snowflake", "cold winter nord"},
    {"🌿", "herb", "leaf nature green"},
    {"🐧", "penguin", "linux tux"},
    {"🪐", "ringed planet", "jupiter orbit space tenrin"},

    // Arrows & navigation symbols
    {"→", "right arrow", "arrow next to"},
    {"←", "left arrow", "arrow back prev"},
    {"↑", "up arrow", "arrow"},
    {"↓", "down arrow", "arrow"},
    {"↔", "left right arrow", "arrow both"},
    {"↕", "up down arrow", "arrow vertical"},
    {"↗", "north east arrow", "arrow external link"},
    {"↘", "south east arrow", "arrow"},
    {"⇒", "double right arrow", "implies arrow"},
    {"⇐", "double left arrow", "arrow"},
    {"⇔", "double both arrow", "iff arrow"},
    {"↩", "return arrow", "enter newline"},
    {"⌘", "command key", "super meta mac"},
    {"⌥", "option key", "alt"},
    {"⇧", "shift key", "shift"},
    {"⌃", "control key", "ctrl"},
    {"⌫", "backspace key", "delete"},
    {"⇥", "tab key", "tab"},

    // Typography & punctuation
    {"—", "em dash", "dash long punctuation"},
    {"–", "en dash", "dash range punctuation"},
    {"…", "ellipsis", "dots three"},
    {"·", "middle dot", "interpunct separator bullet"},
    {"•", "bullet", "list dot"},
    {"§", "section sign", "legal paragraph"},
    {"©", "copyright", "c legal"},
    {"®", "registered", "r legal"},
    {"™", "trademark", "tm legal"},
    {"°", "degree", "temp angle"},
    {"£", "pound sterling", "gbp currency money"},
    {"€", "euro sign", "eur currency money"},
    {"¥", "yen sign", "jpy currency money"},
    {"¢", "cent sign", "currency"},
    {"“", "left double quote", "quote smart"},
    {"”", "right double quote", "quote smart"},
    {"‘", "left single quote", "quote smart"},
    {"’", "right single quote", "apostrophe quote"},

    // Maths & logic symbols
    {"×", "multiplication", "times multiply cross"},
    {"÷", "division", "divide math"},
    {"±", "plus minus", "math tolerance"},
    {"≠", "not equal", "math diff"},
    {"≈", "approximately", "about almost equal"},
    {"≤", "less or equal", "lte math"},
    {"≥", "greater or equal", "gte math"},
    {"∞", "infinity", "forever math"},
    {"√", "square root", "sqrt math"},
    {"π", "pi", "greek math"},
    {"Δ", "delta", "change diff greek"},
    {"λ", "lambda", "function greek"},
    {"μ", "mu", "micro greek"},
    {"Ω", "omega", "ohm greek"},
    {"∑", "summation", "sum sigma math"},
    {"✓", "check symbol", "tick ok done"},
    {"✗", "cross symbol", "x fail no"},
    {"★", "black star", "star favourite rating"},
    {"☆", "white star", "star outline"},
    {"¯\\_(ツ)_/¯", "shrug", "dunno whatever kaomoji"},
};

} // namespace

QList<Result> search(const QString &query)
{
    const QString q = query.trimmed();
    QList<Result> out;
    int idx = 0;
    for (const Entry &e : kEntries) {
        const QString name = QString::fromUtf8(e.name);
        const QString kw = QString::fromUtf8(e.keywords);
        int score = 0;
        if (q.isEmpty()) {
            score = 1000 - idx;
        } else {
            score = Fuzzy::scoreItem(q, name, kw);
        }
        if (score > 0) {
            Result r;
            r.id = QStringLiteral("emoji:%1").arg(idx);
            r.title = name;
            r.subtitle = kw;
            r.category = QStringLiteral("Symbol");
            r.glyph = QString::fromUtf8(e.glyph);
            r.actionKind = QStringLiteral("type");
            r.actionPayload = r.glyph;
            r.secondaryPayload = r.glyph;
            r.enterLabel = QStringLiteral("Type");
            r.shiftEnterLabel = QStringLiteral("Copy");
            r.score = score;
            out.append(r);
        }
        ++idx;
    }
    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    if (out.size() > 40)
        out.resize(40);
    return out;
}

} // namespace Emoji
