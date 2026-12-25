// Offline unit tests for Tenrin Command Bar (runs in `makepkg` check()).
#include "calc.h"
#include "convert.h"
#include "devtools.h"
#include "emoji.h"
#include "fuzzy.h"
#include "providers.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTimeZone>
#include <cmath>
#include <cstdio>

namespace {

int g_failed = 0;

void expect(bool cond, const char *what)
{
    if (!cond) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++g_failed;
    }
}

void testFuzzy()
{
    expect(Fuzzy::matchScore("foot", "Foot") == 1000, "exact match scores 1000");
    expect(Fuzzy::matchScore("foo", "Foot") > Fuzzy::matchScore("oot", "Foot"),
           "prefix outranks substring");
    expect(Fuzzy::matchScore("tw", "Tenrin Write") > 0, "word-boundary subsequence matches");
    expect(Fuzzy::matchScore("xyz", "Tenrin Write") == 0, "non-match scores 0");
}

void testCalc()
{
    auto a = Calc::evaluate("12*8 + 15%");
    expect(a.has_value() && std::fabs(a->value - 110.4) < 1e-9 && a->formatted == "110.4",
           "calculator percentage addition 12*8 + 15% == 110.4");

    auto b = Calc::evaluate("15% of 200");
    expect(b.has_value() && b->formatted == "30", "15% of 200 == 30");

    auto c = Calc::evaluate("sqrt(144) + 2^3");
    expect(c.has_value() && c->formatted == "20", "sqrt(144) + 2^3 == 20");

    auto d = Calc::evaluate("0xff");
    expect(d.has_value() && d->formatted == "255" && d->detail.contains("0xFF"),
           "hex literal 0xff == 255");

    expect(!Calc::evaluate("firefox").has_value(), "bare word is not a calculation");
    expect(!Calc::evaluate("42").has_value(), "bare number is not a calculation");
    expect(!Calc::evaluate("10 / 0").has_value(), "division by zero rejected");
}

void testConvert()
{
    auto km = Convert::evaluateUnits("5 km to mi");
    expect(km.has_value() && km->title.startsWith("3.1068"), "5 km to mi");

    auto temp = Convert::evaluateUnits("32 f to c");
    expect(temp.has_value() && temp->title == "0 °C", "32 f to c == 0 °C");

    auto data = Convert::evaluateUnits("2 gib to mib");
    expect(data.has_value() && data->title == "2048 MiB", "2 gib to mib == 2048 MiB");

    expect(!Convert::evaluateUnits("5 km to kg").has_value(), "mismatched unit families rejected");

    // Currency cache round-trip
    QTemporaryDir tmp;
    const QString cacheFile = tmp.filePath("rates.json");
    const QByteArray apiJson = R"({"base":"USD","date":"2026-12-22","rates":{"EUR":0.90,"GBP":0.80}})";
    auto saved = Convert::parseAndSaveRates(apiJson, cacheFile, QDate(2026, 12, 22));
    expect(saved.has_value() && !Convert::ratesNeedRefresh(*saved, QDate(2026, 12, 22)),
           "saved currency rates marked fresh for today");
    const auto reloaded = Convert::loadRates(cacheFile);
    bool isCur = false;
    auto eur = Convert::evaluateCurrency("100 usd to eur", reloaded, &isCur);
    expect(isCur && eur.has_value() && eur->title == "90.00 EUR", "100 usd to eur == 90.00 EUR");

    // Locale home currency & bare currency shorthand ($50, £50, €50, ¥5000)
    expect(Convert::homeCurrency(QLocale(QStringLiteral("en_GB"))) == "GBP",
           "en_GB home currency is GBP");
    expect(Convert::homeCurrency(QLocale(QStringLiteral("en_US"))) == "USD",
           "en_US home currency is USD");
    expect(Convert::homeCurrency(QLocale(QStringLiteral("de_DE"))) == "EUR",
           "de_DE home currency is EUR");

    auto bareUsdToGbp = Convert::evaluateCurrency("$50", reloaded, &isCur, "GBP");
    expect(isCur && bareUsdToGbp.has_value() && bareUsdToGbp->title == "40.00 GBP",
           "$50 with home GBP == 40.00 GBP");

    auto bareGbpWhenHomeGbp = Convert::evaluateCurrency("£50", reloaded, &isCur, "GBP");
    expect(isCur && bareGbpWhenHomeGbp.has_value() && bareGbpWhenHomeGbp->title == "62.50 USD",
           "£50 when home is already GBP falls back to USD");

    auto bareUsdWhenHomeUsd = Convert::evaluateCurrency("$100", reloaded, &isCur, "USD");
    expect(isCur && bareUsdWhenHomeUsd.has_value() && bareUsdWhenHomeUsd->title == "90.00 EUR",
           "$100 when home is already USD falls back to EUR");

    auto bareEurSuffix = Convert::evaluateCurrency("90€", reloaded, &isCur, "GBP");
    expect(isCur && bareEurSuffix.has_value() && bareEurSuffix->title == "80.00 GBP",
           "90€ suffix shorthand with home GBP == 80.00 GBP");

    const auto defaults = Convert::defaultRates();
    auto bareJpy = Convert::evaluateCurrency("¥5000", defaults, &isCur, "GBP");
    expect(isCur && bareJpy.has_value() && bareJpy->title.endsWith(" GBP"),
           "¥5000 converts to home GBP");

    // Time zone & date math
    const QDateTime fixedNow(QDate(2026, 12, 22), QTime(12, 0, 0), QTimeZone::utc());
    auto tz = Convert::evaluateTimeAndDate("time in tokyo", fixedNow);
    expect(tz.has_value() && tz->title == "21:00", "time in tokyo from 12:00 UTC == 21:00");

    auto days = Convert::evaluateTimeAndDate("days until dec 25", fixedNow);
    expect(days.has_value() && days->title == "3 days", "days until dec 25 from dec 22 == 3 days");

    auto unixDt = Convert::evaluateTimeAndDate("unix 1700000000", fixedNow);
    expect(unixDt.has_value() && unixDt->title.startsWith("2023-11-14T22:13:20"),
           "unix timestamp decoded");
}

void testDevTools()
{
    auto u = DevTools::evaluate("uuid");
    expect(u.size() == 2 && u.first().title.size() == 36, "uuid generates 36-char v4");

    auto sha = DevTools::evaluate("sha256 hello");
    expect(sha.size() == 1
               && sha.first().title == "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
           "sha256 hello");

    auto b64 = DevTools::evaluate("base64 tenrin");
    expect(b64.size() == 1 && b64.first().title == "dGVucmlu", "base64 tenrin");

    auto b64d = DevTools::evaluate("b64d dGVucmlu");
    expect(b64d.size() == 1 && b64d.first().title == "tenrin", "b64d dGVucmlu");

    auto col = DevTools::evaluate("#7aa2f7");
    expect(col.size() == 1 && col.first().swatchColor == "#7aa2f7"
               && col.first().subtitle == "rgb(122, 162, 247)",
           "hex colour preview");
}

void testEmoji()
{
    auto fire = Emoji::search("fire");
    expect(!fire.isEmpty() && fire.first().glyph == "🔥", ":fire matches flame emoji");
    expect(!fire.isEmpty() && fire.first().actionKind == "type"
               && fire.first().enterLabel == "Type"
               && fire.first().shiftEnterLabel == "Copy"
               && fire.first().secondaryPayload == "🔥",
           "emoji Enter auto-types and Shift+Enter copies");

    auto arrow = Emoji::search("right arrow");
    expect(!arrow.isEmpty() && arrow.first().glyph == "→", ":right arrow matches →");
}

void testProviders()
{
    expect(Providers::cleanExecLine("flea --gui %U") == "flea --gui", "Exec field code stripped");

    QTemporaryDir tmp;
    // Desktop file parsing
    const QString desktopPath = tmp.filePath("demo.desktop");
    {
        QFile f(desktopPath);
        expect(f.open(QIODevice::WriteOnly), "create demo.desktop");
        f.write("[Desktop Entry]\nType=Application\nName=Demo App\nComment=Sample tool\nExec=demo %F\n");
    }
    auto parsed = Providers::parseDesktopFile(desktopPath, "demo.desktop");
    expect(parsed.has_value() && parsed->name == "Demo App" && parsed->execLine == "demo",
           "parseDesktopFile parses valid entry");

    // Directory browsing
    QDir(tmp.path()).mkdir("sub");
    const auto browsed = Providers::browsePath(tmp.path() + "/");
    expect(browsed.size() >= 2, "browsePath lists open-folder and subentries");

    // Hyprland clients JSON (cached WindowEntry + plain search)
    const QByteArray hyprJson =
        R"([{"address":"0x123","mapped":true,"class":"foot","title":"Terminal","workspace":{"id":1,"name":"1"}},
            {"address":"0x456","mapped":true,"class":"tenrin-commandbar","title":"Command Bar","workspace":{"id":1,"name":"1"}}])";
    const auto winEntries = Providers::parseHyprlandClientEntries(hyprJson);
    expect(winEntries.size() == 1 && winEntries.first().address == "0x123",
           "parseHyprlandClientEntries caches mapped non-self windows");
    const auto allWins = Providers::searchWindows(winEntries, "");
    expect(allWins.size() == 1 && allWins.first().actionPayload == "0x123",
           "searchWindows lists cached windows");
    const auto wins = Providers::parseHyprlandClients(hyprJson, "term");
    expect(wins.size() == 1 && wins.first().actionPayload == "0x123",
           "parseHyprlandClients filters self and matches title");
    expect(Providers::searchWindows(winEntries, "nomatch").isEmpty(),
           "searchWindows returns empty on non-matching plain query");

    // Chromium bookmarks JSON
    const QByteArray bmJson =
        R"({"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[
            {"type":"url","name":"Tenrin Linux","url":"https://tenrinlinux.org"}]}}})";
    const auto bms = Providers::parseChromiumBookmarks(bmJson);
    expect(bms.size() == 1 && bms.first().title == "Tenrin Linux",
           "parseChromiumBookmarks extracts nested URLs");

    // Clipboard JSON
    const QByteArray clipJson =
        R"({"on":true,"copies":[{"id":"123-abc.txt","kind":"text","preview":"hello world","lines":1,"bytes":11,"when":1700000000}]})";
    const auto clips = Providers::parseClipboardJson(clipJson, "hello");
    expect(clips.size() == 1 && clips.first().actionPayload == "123-abc.txt",
           "parseClipboardJson matches preview");

    // Built-in overridable web keywords + direct http(s):// URLs in commands
    const auto builtinWeb = Providers::defaultWebCommands();
    expect(builtinWeb.size() == 6, "6 built-in web keywords (ddg, g, yt, gh, wiki, arch)");
    bool exact = false;
    const auto ddgRes = Providers::matchCustomCommands(builtinWeb, "ddg hyprland wayland", &exact);
    expect(exact && ddgRes.size() == 1 && ddgRes.first().actionKind == "url"
               && ddgRes.first().actionPayload == "https://duckduckgo.com/?q=hyprland%20wayland"
               && ddgRes.first().category == "Web",
           "built-in ddg keyword opens DuckDuckGo URL directly");

    // Bare keyword without trailing space does not hijack plain search
    const auto bareG = Providers::matchCustomCommands(builtinWeb, "g", &exact);
    expect(!exact && bareG.size() == 1 && bareG.first().actionKind == "query"
               && bareG.first().score < 400,
           "bare 'g' does not hijack app search before space");

    // Trailing space activates exact keyword prompt mode
    const auto gSpace = Providers::matchCustomCommands(builtinWeb, "g ", &exact);
    expect(exact && gSpace.size() == 1 && gSpace.first().actionKind == "query",
           "'g ' enters exact keyword prompt mode");

    // User override replaces built-in keyword and supports direct URLs with or without %s
    const auto userCmds = Providers::parseCustomCommands(
        "# comment\n"
        "g = Kagi | https://kagi.com/search?q=%s\n"
        "docs = Tenrin Docs | https://tenrinlinux.org\n"
        "sh = Shell | echo %s\n");
    const auto mergedCmds = Providers::mergeCustomCommands(builtinWeb, userCmds);
    const auto kagiRes = Providers::matchCustomCommands(mergedCmds, "g arch linux", &exact);
    expect(exact && kagiRes.size() == 1 && kagiRes.first().title == "Kagi: arch linux"
               && kagiRes.first().actionKind == "url"
               && kagiRes.first().actionPayload == "https://kagi.com/search?q=arch%20linux",
           "user override replaces built-in 'g' with Kagi direct URL");

    const auto docsRes = Providers::matchCustomCommands(mergedCmds, "docs", &exact);
    expect(exact && docsRes.size() == 1 && docsRes.first().actionKind == "url"
               && docsRes.first().actionPayload == "https://tenrinlinux.org",
           "direct https:// URL without %s opens cleanly");

    const auto shRes = Providers::matchCustomCommands(mergedCmds, "sh hello world", &exact);
    expect(exact && shRes.size() == 1 && shRes.first().actionKind == "command"
               && shRes.first().actionPayload == "echo 'hello world'",
           "shell custom command safely quotes %s");

    // AI agent config, inline picker when no default is set, and web chat options
    const auto emptyCfg = Providers::parseAgentConfig("# no agents yet\n");
    expect(emptyCfg.defaultAgent.isEmpty() && emptyCfg.configuredIds.isEmpty(),
           "empty agents config has no default");

    const auto aiPicker = Providers::evaluateAi("explain btrfs", emptyCfg, {"claude", "codex"});
    expect(aiPicker.size() >= 6 && aiPicker[0].id == "ai:agent:claude"
               && aiPicker[1].id == "ai:agent:codex"
               && aiPicker[0].actionPayload == QStringLiteral("claude") + QChar(0x1f) + QStringLiteral("explain btrfs"),
           "no default set shows inline picker of installed CLI agents first");
    bool hasClaudeWeb = false, hasChatGpt = false, hasGeminiWeb = false;
    for (const Result &r : aiPicker) {
        if (r.id == "ai:web:claude" && r.actionKind == "url"
            && r.actionPayload == "https://claude.ai/new?q=explain%20btrfs")
            hasClaudeWeb = true;
        if (r.id == "ai:web:chatgpt" && r.actionKind == "url"
            && r.actionPayload == "https://chatgpt.com/?q=explain%20btrfs")
            hasChatGpt = true;
        if (r.id == "ai:web:gemini" && r.actionKind == "url-copy"
            && r.secondaryPayload == "explain btrfs")
            hasGeminiWeb = true;
    }
    expect(hasClaudeWeb && hasChatGpt && hasGeminiWeb,
           "ai <prompt> includes Claude, ChatGPT and Gemini web chat options");

    const auto aiWebOnly = Providers::evaluateAi("hello", emptyCfg, {});
    expect(!aiWebOnly.isEmpty() && aiWebOnly.first().id == "ai:web:claude",
           "with no default and no CLI agents, web chat sits at the top");

    const auto defCfg = Providers::parseAgentConfig("default=codex\naccount=claude|Personal\n");
    expect(defCfg.defaultAgent == "codex" && defCfg.configuredIds.contains("claude"),
           "parseAgentConfig reads default and accounts");
    const auto aiDefault = Providers::evaluateAi("fix bug", defCfg, {"claude", "codex"});
    expect(!aiDefault.isEmpty() && aiDefault.first().id == "ai:agent:codex"
               && aiDefault.first().actionPayload == QStringLiteral("codex") + QChar(0x1f) + QStringLiteral("fix bug"),
           "configured default agent ranks first in ai <prompt>");

    // Web URL detection
    auto web = Providers::detectWebUrl("localhost:3000");
    expect(web.has_value() && web->actionPayload == "http://localhost:3000", "localhost URL detected");
    auto dom = Providers::detectWebUrl("tenrinlinux.org");
    expect(dom.has_value() && dom->actionPayload == "https://tenrinlinux.org", "domain URL detected");

    // Themes, capture actions & help
    expect(Providers::searchThemes("").first().actionPayload == "Matte-Black", "Tenrin's own theme comes first");
    expect(Providers::searchThemes("tokyo").size() >= 1, "Tokyo Night theme present");
    expect(Providers::searchSystemActions("screenshot").size() >= 1, "Capture screenshot actions present");
    expect(Providers::searchSystemActions("record").size() >= 1, "Capture recording actions present");
    expect(Providers::helpItems().size() >= 10, "help lists all command prefixes");
}

} // namespace

int main(int argc, char *argv[])
{
    QCoreApplication app(argc, argv);
    testFuzzy();
    testCalc();
    testConvert();
    testDevTools();
    testEmoji();
    testProviders();
    if (g_failed == 0) {
        std::puts("tenrin-commandbar-check: all checks passed");
        return 0;
    }
    std::fprintf(stderr, "tenrin-commandbar-check: %d check(s) failed\n", g_failed);
    return 1;
}
