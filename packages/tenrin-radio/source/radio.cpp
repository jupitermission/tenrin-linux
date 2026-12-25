#include "radio.h"
#include "reason.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QCoreApplication>
#include <QJSEngine>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalSocket>
#include <QMediaMetaData>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QSaveFile>
#include <QVariantMap>
#include <cerrno>
#include <cmath>
#include <cstring>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

Radio *Radio::instance = nullptr;

QString radioSocketPath()
{
    QString runtime = qEnvironmentVariable("XDG_RUNTIME_DIR");
    if (runtime.isEmpty())
        runtime = QDir::tempPath();
    return runtime + QStringLiteral("/tenrin-radio.socket");
}

static QString statePath()
{
    QString state = qEnvironmentVariable("XDG_STATE_HOME");
    if (state.isEmpty())
        state = QDir::homePath() + QStringLiteral("/.local/state");
    return state + QStringLiteral("/tenrin/radio");
}

Radio::Radio(QObject *parent) : QObject(parent)
{
    instance = this;
    m_player.setAudioOutput(&m_output);
    m_player.setAudioBufferOutput(&m_buffers);
    for (int i = 0; i < Spectrum::bandCount; ++i) {
        m_bands.append(0.0);
        m_peaks.append(0.0);
    }

    connect(&m_player, &QMediaPlayer::playbackStateChanged, this, &Radio::updateFromPlayer);
    connect(&m_player, &QMediaPlayer::mediaStatusChanged, this, &Radio::updateFromPlayer);
    connect(&m_player, &QMediaPlayer::errorOccurred, this, [this](QMediaPlayer::Error, const QString &reason) {
        if (!m_wanted)
            return;
        // From a web address, the server's own answer explains it better
        // (explain); until it comes, no reason rather than a misleading one.
        if (!explain())
            fail(reason.isEmpty() ? QStringLiteral("The stream couldn't be played.") : reason);
    });

    // No sound within 20 seconds: say so, rather than wait without end.
    m_patience.setSingleShot(true);
    m_patience.setInterval(20000);
    connect(&m_patience, &QTimer::timeout, this, [this] {
        if (m_wanted && !m_heard)
            fail(QStringLiteral("No sound came from the station in 20 seconds. It may be off the air, or its address may have changed."));
    });

    connect(&m_relay, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (m_wanted && error == QProcess::FailedToStart)
            fail(QStringLiteral("This station needs ffmpeg, which isn't installed."));
    });
    connect(&m_relay, &QProcess::finished, this, [this] {
        if (!m_wanted)
            return; // stopped on purpose
        const QStringList said = QString::fromUtf8(m_relay.readAllStandardError()).trimmed().split('\n');
        if (!explain())
            fail(said.last().isEmpty() ? QStringLiteral("The station stopped sending sound.") : said.last());
    });
    connect(&m_player, &QMediaPlayer::metaDataChanged, this, [this] {
        const QString words = m_player.metaData().stringValue(QMediaMetaData::Title).trimmed();
        if (words != m_nowPlaying && words != m_currentName) {
            m_nowPlaying = words;
            emit nowPlayingChanged();
        }
    });

    connect(&m_buffers, &QAudioBufferOutput::audioBufferReceived, this, [this](const QAudioBuffer &buffer) {
        m_spectrum.add(buffer);
        if (m_wanted && !m_heard) { // the first sound: now it's really playing
            m_heard = true;
            m_patience.stop();
            updateFromPlayer();
        }
    });
    // About 30 pictures a second while there's sound; none once it's still.
    m_frame.setInterval(33);
    connect(&m_frame, &QTimer::timeout, this, [this] {
        const QList<qreal> levels = m_spectrum.step(); // falls by itself once no sound arrives
        QVariantList bands;
        bool still = true;
        for (qreal level : levels) {
            bands.append(level);
            still = still && level <= 0.0;
        }
        QVariantList peaks;
        for (qreal peak : m_spectrum.peaks()) {
            peaks.append(peak);
            still = still && peak <= 0.0;
        }
        if (bands != m_bands || peaks != m_peaks) {
            m_bands = bands;
            m_peaks = peaks;
            emit bandsChanged();
        }
        if (still && m_situation != QLatin1String("playing"))
            m_frame.stop();
    });

    // The stations file is the person's: read it again whenever it changes.
    connect(&m_watcher, &QFileSystemWatcher::fileChanged, this, &Radio::reloadStations);
    connect(&m_watcher, &QFileSystemWatcher::directoryChanged, this, &Radio::reloadStations);
    reloadStations();
    loadState();

    connect(&m_server, &QLocalServer::newConnection, this, [this] {
        while (QLocalSocket *socket = m_server.nextPendingConnection()) {
            connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
            connect(socket, &QLocalSocket::readyRead, socket, [this, socket] {
                if (!socket->canReadLine())
                    return;
                const QStringList words = QString::fromUtf8(socket->readLine()).chopped(1).split('\t');
                socket->write(command(words).toUtf8() + '\n');
                socket->flush();
                socket->disconnectFromServer();
            });
        }
    });
}

Radio::~Radio()
{
    m_wanted = false;
    stopRelay();
}

Radio *Radio::create(QQmlEngine *, QJSEngine *)
{
    QJSEngine::setObjectOwnership(instance, QJSEngine::CppOwnership);
    return instance;
}

bool Radio::listen()
{
    m_server.setSocketOptions(QLocalServer::UserAccessOption);
    if (m_server.listen(radioSocketPath()))
        return true;
    QLocalServer::removeServer(radioSocketPath()); // left behind by a Radio that crashed
    return m_server.listen(radioSocketPath());
}

QVariantList Radio::stations() const
{
    QVariantList list;
    for (const Station &s : m_stations)
        list.append(QVariantMap{{"name", s.name}, {"url", s.url}});
    return list;
}

QString Radio::currentName() const
{
    return m_currentName;
}

int Radio::findExact(const QString &name) const
{
    for (int i = 0; i < m_stations.size(); ++i)
        if (m_stations[i].name.compare(name, Qt::CaseInsensitive) == 0)
            return i;
    return -1;
}

int Radio::find(const QString &name) const
{
    if (const int exact = findExact(name); exact >= 0)
        return exact;
    for (int i = 0; i < m_stations.size(); ++i) // then the first that starts so
        if (m_stations[i].name.startsWith(name, Qt::CaseInsensitive))
            return i;
    return -1;
}

void Radio::reloadStations()
{
    m_stations = Stations::read();
    const int was = m_current;
    // Only the very name: "RTE Radio 1" mustn't become "RTE Radio 1 Extra".
    m_current = m_currentName.isEmpty() ? -1 : findExact(m_currentName);
    if (m_current >= 0) {
        m_currentName = m_stations[m_current].name;
    } else if (!m_currentName.isEmpty()) {
        // Its station was removed: removing means you don't want it, so it
        // stops, and nothing is named as playing (the maintainer, 2026-12-15).
        m_wanted = false;
        m_patience.stop();
        stopRelay();
        m_player.stop();
        m_currentName.clear();
        if (!m_nowPlaying.isEmpty()) {
            m_nowPlaying.clear();
            emit nowPlayingChanged();
        }
        setSituation(QStringLiteral("stopped"));
        saveState();
    }
    emit stationsChanged();
    if (m_current != was || m_currentName.isEmpty())
        emit currentChanged();
    // Folders made one after another (a first `tenrin radio add`) can each
    // arrive before the watch on them: once the watch moves, read again.
    if (watchStations())
        QTimer::singleShot(0, this, &Radio::reloadStations);
}

// The stations file, and the folder it's in, or will be in: a file that
// doesn't exist yet can only be seen arriving through a folder, and its own
// folder may not exist yet either (a new home has no ~/.config/tenrin), so
// the nearest one that does. An editor replaces the file, which ends the
// watch on it, so this runs again after every change. True if the watch moved.
bool Radio::watchStations()
{
    const QFileInfo file(Stations::path());
    QStringList wanted;
    if (file.exists())
        wanted << file.absoluteFilePath();
    QString folder = file.absolutePath();
    while (!QFileInfo(folder).isDir() && folder != QDir::rootPath())
        folder = QFileInfo(folder).absolutePath();
    wanted << folder;
    const QStringList watched = m_watcher.files() + m_watcher.directories();
    bool moved = false;
    for (const QString &path : watched)
        if (!wanted.contains(path))
            moved = m_watcher.removePath(path) || moved;
    for (const QString &path : wanted)
        if (!watched.contains(path))
            moved = m_watcher.addPath(path) || moved;
    return moved;
}

// The player says only what it was told ("Could not open file" for a page
// that isn't there): for a station on the web, fail at once with no reason,
// ask its server once more, and say what it answered in plain words, if the
// same station is still the one that failed. False for other addresses.
bool Radio::explain()
{
    const QUrl url = m_current >= 0 ? QUrl(m_stations[m_current].url) : QUrl();
    if (url.scheme() != QLatin1String("http") && url.scheme() != QLatin1String("https"))
        return false;
    fail({});
    if (QNetworkReply *earlier = m_asking) { // its answer no longer counts
        m_asking = nullptr;
        earlier->abort();
    }
    QNetworkRequest request(url);
    request.setTransferTimeout(10000);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::NoLessSafeRedirectPolicy);
    QNetworkReply *reply = m_network.get(request);
    m_asking = reply;
    const QString station = m_currentName;
    // A stream never ends: the answer's first lines are enough.
    connect(reply, &QNetworkReply::metaDataChanged, reply, [reply] {
        if (reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).isValid())
            reply->abort();
    });
    connect(reply, &QNetworkReply::finished, this, [this, reply, station] {
        reply->deleteLater();
        if (reply != m_asking)
            return;
        m_asking = nullptr;
        if (m_situation != QLatin1String("failed") || m_currentName != station)
            return; // played something else meanwhile
        const int status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const QString words = plainReason(status, reply->error());
        setSituation(QStringLiteral("failed"), words.isEmpty()
            ? QStringLiteral("The station answered, but Radio couldn't play what it sent.") : words);
    });
    return true;
}

void Radio::setSituation(const QString &situation, const QString &failure)
{
    if (situation == m_situation && failure == m_failure)
        return;
    m_situation = situation;
    m_failure = failure;
    emit situationChanged();
    if (m_seen && (situation == QLatin1String("playing") || !m_frame.isActive()))
        m_frame.start();
}

void Radio::updateFromPlayer()
{
    if (!m_wanted)
        return;
    switch (m_player.mediaStatus()) {
    case QMediaPlayer::LoadingMedia:
    case QMediaPlayer::StalledMedia:
    case QMediaPlayer::BufferingMedia:
        setSituation(QStringLiteral("connecting"));
        break;
    case QMediaPlayer::LoadedMedia:
    case QMediaPlayer::BufferedMedia:
        if (m_player.playbackState() == QMediaPlayer::PlayingState)
            setSituation(m_heard ? QStringLiteral("playing") : QStringLiteral("connecting"));
        break;
    case QMediaPlayer::EndOfMedia:
        fail(QStringLiteral("The station stopped sending sound."));
        break;
    case QMediaPlayer::InvalidMedia:
        break; // errorOccurred gives the reason
    case QMediaPlayer::NoMedia:
        break;
    }
}

void Radio::play(int index)
{
    if (index < 0 || index >= m_stations.size())
        return;
    if (index != m_current || m_stations[index].name != m_currentName) {
        m_current = index;
        m_currentName = m_stations[index].name;
        emit currentChanged();
    }
    if (!m_nowPlaying.isEmpty()) {
        m_nowPlaying.clear();
        emit nowPlayingChanged();
    }
    m_wanted = false;
    stopRelay(); // first, so the player isn't left waiting on the pipe
    m_player.stop();
    m_player.setSource(QUrl()); // let go of the last station completely
    m_spectrum.clear();
    m_heard = false;
    m_wanted = true;
    setSituation(QStringLiteral("connecting"));
    const QUrl url(m_stations[index].url);
    if (url.path().endsWith(QLatin1String(".m3u8"), Qt::CaseInsensitive)) {
        if (!startRelay(url))
            return;
        m_player.setSource(QUrl::fromLocalFile(m_pipe));
    } else {
        m_player.setSource(url);
    }
    m_player.play(); // always the live sound, never a recording of a moment ago
    m_patience.start();
    saveState();
}

void Radio::fail(const QString &reason)
{
    m_wanted = false;
    m_patience.stop();
    stopRelay(); // first, so the player isn't left waiting on the pipe
    m_player.stop();
    setSituation(QStringLiteral("failed"), reason);
}

bool Radio::startRelay(const QUrl &url)
{
    // A new name each time: the player ignores an address it already has.
    static int relays = 0;
    m_pipe = QFileInfo(radioSocketPath()).absolutePath()
        + QStringLiteral("/tenrin-radio-%1-%2.aac").arg(QCoreApplication::applicationPid()).arg(++relays);
    QFile::remove(m_pipe);
    if (::mkfifo(QFile::encodeName(m_pipe).constData(), 0600) != 0) {
        fail(QStringLiteral("Radio couldn't make its pipe for this station: %1").arg(QString::fromLocal8Bit(strerror(errno))));
        return false;
    }
    // The sound as it comes, unchanged (-c:a copy), in a plain AAC stream
    // with no clock of its own (ADTS).
    m_relay.setProgram(QStringLiteral("ffmpeg"));
    m_relay.setArguments({"-hide_banner", "-loglevel", "error", "-nostdin",
                          "-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_on_network_error", "1",
                          "-i", url.toString(QUrl::FullyEncoded), "-vn", "-c:a", "copy", "-f", "adts", "-y", m_pipe});
    m_relay.start();
    return true;
}

void Radio::stopRelay()
{
    if (m_relay.state() != QProcess::NotRunning) {
        m_relay.kill();
        m_relay.waitForFinished(1000);
    }
    if (m_pipe.isEmpty())
        return;
    // A player still waiting to open the pipe would wait for ever: open the
    // other end for a moment, so it opens and finds the stream has ended.
    const int end = ::open(QFile::encodeName(m_pipe).constData(), O_WRONLY | O_NONBLOCK);
    if (end >= 0)
        ::close(end);
    QFile::remove(m_pipe);
    m_pipe.clear();
}

void Radio::toggle(int chosen)
{
    if (m_situation == QLatin1String("playing") || m_situation == QLatin1String("connecting"))
        pause();
    else if (chosen >= 0 && chosen != m_current)
        play(chosen);
    else
        play(m_current >= 0 ? m_current : 0);
}

// Radio is live: pausing lets go of the stream, and playing again joins the
// station where it is now.
void Radio::pause()
{
    if (m_situation != QLatin1String("playing") && m_situation != QLatin1String("connecting"))
        return;
    m_wanted = false;
    m_patience.stop();
    stopRelay(); // first, so the player isn't left waiting on the pipe
    m_player.stop();
    setSituation(QStringLiteral("paused"));
}

void Radio::setSeen(bool seen)
{
    m_seen = seen;
    if (!seen)
        m_frame.stop();
    else if (m_situation == QLatin1String("playing"))
        m_frame.start();
}

void Radio::stop()
{
    m_wanted = false;
    m_patience.stop();
    stopRelay(); // first, so the player isn't left waiting on the pipe
    m_player.stop();
    setSituation(QStringLiteral("stopped"));
}

void Radio::toggleMute()
{
    m_output.setMuted(!m_output.isMuted());
    emit volumeChanged();
}

void Radio::changeVolume(int by)
{
    setVolume(m_volume + by);
}

void Radio::setVolume(int volume)
{
    volume = std::clamp(volume, 0, 100);
    if (muted())
        toggleMute();
    if (volume == m_volume)
        return;
    m_volume = volume;
    // Linear steps on the readout, heard evenly: the ear hears loudness as a
    // power of the signal.
    m_output.setVolume(float(std::pow(volume / 100.0, 2.0)));
    emit volumeChanged();
    saveState();
}

QString Radio::addStation(const QString &name, const QString &url)
{
    const QString failed = Stations::add(name, url);
    if (failed.isEmpty())
        reloadStations(); // at once, not when the file watch notices
    return failed;
}

QString Radio::removeStation(const QString &name)
{
    const QString failed = Stations::remove(name);
    if (failed.isEmpty())
        reloadStations();
    return failed;
}

void Radio::saveState() const
{
    QDir().mkpath(QFileInfo(statePath()).absolutePath());
    QSaveFile file(statePath());
    if (!file.open(QIODevice::WriteOnly | QIODevice::Text))
        return;
    file.write(QStringLiteral("station=%1\nvolume=%2\n").arg(m_currentName).arg(m_volume).toUtf8());
    file.commit();
}

void Radio::loadState()
{
    QFile file(statePath());
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return;
    for (const QString &line : QString::fromUtf8(file.readAll()).split('\n')) {
        const qsizetype at = line.indexOf('=');
        if (at <= 0)
            continue;
        const QString key = line.left(at), value = line.mid(at + 1);
        if (key == QLatin1String("station") && findExact(value) >= 0) {
            m_current = findExact(value);
            m_currentName = m_stations[m_current].name;
        } else if (key == QLatin1String("volume")) {
            m_volume = std::clamp(value.toInt(), 0, 100);
        }
    }
    m_output.setVolume(float(std::pow(m_volume / 100.0, 2.0)));
}

QString Radio::status() const
{
    QJsonObject o{{"open", true},
                  {"situation", m_situation},
                  {"station", m_currentName.isEmpty() ? QJsonValue() : QJsonValue(m_currentName)},
                  {"now_playing", m_nowPlaying.isEmpty() ? QJsonValue() : QJsonValue(m_nowPlaying)},
                  {"volume", m_volume}};
    if (!m_failure.isEmpty())
        o.insert("failure", m_failure);
    return QString::fromUtf8(QJsonDocument(o).toJson(QJsonDocument::Compact));
}

QString Radio::command(const QStringList &words)
{
    const QString verb = words.value(0);
    const QString rest = words.mid(1).join(' ').trimmed();
    if (verb == QLatin1String("show")) {
        emit showRequested();
        return QStringLiteral("ok");
    }
    if (verb == QLatin1String("play")) {
        if (m_stations.isEmpty())
            return QStringLiteral("error\tThere are no stations yet. Add one with: tenrin radio add NAME ADDRESS");
        const int index = rest.isEmpty() ? (m_current >= 0 ? m_current : 0) : find(rest);
        if (index < 0)
            return QStringLiteral("error\tThere's no station called “%1”.").arg(rest);
        play(index);
        return QStringLiteral("ok\tPlaying %1.").arg(m_currentName);
    }
    if (verb == QLatin1String("toggle")) {
        toggle(-1);
        return QStringLiteral("ok");
    }
    if (verb == QLatin1String("pause")) {
        pause();
        return QStringLiteral("ok");
    }
    if (verb == QLatin1String("stop")) {
        stop();
        return QStringLiteral("ok");
    }
    if (verb == QLatin1String("next") || verb == QLatin1String("previous")) {
        if (m_stations.isEmpty())
            return QStringLiteral("error\tThere are no stations yet.");
        const int step = verb == QLatin1String("next") ? 1 : -1;
        const int from = m_current >= 0 ? m_current : (step > 0 ? -1 : 0);
        play((from + step + m_stations.size()) % m_stations.size());
        return QStringLiteral("ok\tPlaying %1.").arg(m_currentName);
    }
    if (verb == QLatin1String("volume")) {
        bool number = false;
        const int value = rest.toInt(&number);
        if (rest == QLatin1String("up"))
            changeVolume(5);
        else if (rest == QLatin1String("down"))
            changeVolume(-5);
        else if (number && value >= 0 && value <= 100)
            setVolume(value);
        else if (!rest.isEmpty())
            return QStringLiteral("error\tThe volume is up, down, or a number from 0 to 100.");
        return QStringLiteral("ok\tVolume %1 %.").arg(m_volume);
    }
    if (verb == QLatin1String("status"))
        return QStringLiteral("ok\t") + status();
    return QStringLiteral("error\tRadio doesn't know “%1”.").arg(verb);
}
