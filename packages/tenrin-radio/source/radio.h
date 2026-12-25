// Radio's engine: the stations, the one that's playing, the equaliser's
// levels, and the commands the `tenrin-radio` command line sends.
#pragma once

#include "spectrum.h"
#include "stations.h"

#include <QAudioBufferOutput>
#include <QAudioOutput>
#include <QDir>
#include <QFileSystemWatcher>
#include <QLocalServer>
#include <QMediaPlayer>
#include <QNetworkAccessManager>
#include <QPointer>
#include <QObject>
#include <QProcess>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

class QQmlEngine;
class QJSEngine;

class Radio : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QVariantList stations READ stations NOTIFY stationsChanged)
    Q_PROPERTY(QString stationsPath READ stationsPath CONSTANT)
    Q_PROPERTY(int current READ current NOTIFY currentChanged)          // -1: none chosen yet
    Q_PROPERTY(QString currentName READ currentName NOTIFY currentChanged)
    // stopped, connecting, playing, paused or failed
    Q_PROPERTY(QString situation READ situation NOTIFY situationChanged)
    Q_PROPERTY(QString failure READ failure NOTIFY situationChanged)    // the system's own reason
    Q_PROPERTY(QString nowPlaying READ nowPlaying NOTIFY nowPlayingChanged) // the station's own words
    Q_PROPERTY(int volume READ volume NOTIFY volumeChanged)             // 0 to 100
    Q_PROPERTY(bool muted READ muted NOTIFY volumeChanged)              // silent, the volume remembered
    Q_PROPERTY(QVariantList bands READ bands NOTIFY bandsChanged)
    Q_PROPERTY(QVariantList peaks READ peaks NOTIFY bandsChanged)       // where each band last peaked

public:
    // Made once, by main(); the window gets that one through create(). With
    // no default constructor, QML can't quietly make a second, silent one.
    explicit Radio(QObject *parent);
    static Radio *instance;
    static Radio *create(QQmlEngine *, QJSEngine *);
    ~Radio() override;

    bool listen(); // for the command line; false if another Radio is open

    QVariantList stations() const;
    // As people write it: ~ for the home folder.
    QString stationsPath() const { QString p = Stations::path(); return p.startsWith(QDir::homePath() + '/') ? '~' + p.mid(QDir::homePath().size()) : p; }
    int current() const { return m_current; }
    QString currentName() const;
    QString situation() const { return m_situation; }
    QString failure() const { return m_failure; }
    QString nowPlaying() const { return m_nowPlaying; }
    int volume() const { return m_volume; }
    bool muted() const { return m_output.isMuted(); }
    QVariantList bands() const { return m_bands; }
    QVariantList peaks() const { return m_peaks; }
    void setSeen(bool seen); // nobody can see the window: don't measure for it

    Q_INVOKABLE void play(int index);
    Q_INVOKABLE void toggle(int chosen); // pause what's playing, or play `chosen`
    Q_INVOKABLE void pause();
    Q_INVOKABLE void stop();
    Q_INVOKABLE void changeVolume(int by);
    Q_INVOKABLE void setVolume(int volume); // and turn the sound back on
    Q_INVOKABLE void toggleMute();
    // Add or remove a line of the stations file; empty on success, otherwise
    // what went wrong, in words.
    Q_INVOKABLE QString addStation(const QString &name, const QString &url);
    Q_INVOKABLE QString removeStation(const QString &name);

    QString command(const QStringList &words); // one command line, answered in words
    QString status() const;                    // as JSON

signals:
    void stationsChanged();
    void currentChanged();
    void situationChanged();
    void nowPlayingChanged();
    void volumeChanged();
    void bandsChanged();
    void showRequested();

private:
    void reloadStations();
    void setSituation(const QString &situation, const QString &failure = {});
    void updateFromPlayer();
    void saveState() const;
    void loadState();
    int find(const QString &name) const;      // exact, then the first that starts so: for commands
    int findExact(const QString &name) const; // for the file read again, and the saved state
    bool watchStations();
    bool explain();                           // fail, then ask the station's server why
    bool startRelay(const QUrl &url);
    void stopRelay();
    void fail(const QString &reason);

    QList<Station> m_stations;
    int m_current = -1;
    QString m_currentName;
    QString m_situation = QStringLiteral("stopped");
    QString m_failure;
    QString m_nowPlaying;
    int m_volume = 70;
    bool m_wanted = false; // the person asked for sound
    bool m_heard = false;  // and sound has come: only then is it "playing"
    QTimer m_patience;     // how long to wait for the first sound

    // Streams cut into segments (HLS, an .m3u8 address, as the BBC's) start
    // at a time Qt's player waits on for ever. ffmpeg relays them as one
    // plain stream, through a pipe only this person can open.
    QProcess m_relay;
    QString m_pipe;

    QMediaPlayer m_player;
    QAudioOutput m_output;
    QAudioBufferOutput m_buffers;
    Spectrum m_spectrum;
    QVariantList m_bands;
    QVariantList m_peaks;
    bool m_seen = true;
    QTimer m_frame;
    QFileSystemWatcher m_watcher;
    QNetworkAccessManager m_network;
    QPointer<QNetworkReply> m_asking;
    QLocalServer m_server;
};

QString radioSocketPath();
