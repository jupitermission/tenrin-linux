// What the equaliser shows: the sound that's playing, split into bands from
// the bass to the treble, each a level from 0 to 1. It's measured from the
// real sound, never invented.
#pragma once

#include <QAudioBuffer>
#include <QList>
#include <vector>

class Spectrum
{
public:
    static constexpr int bandCount = 64;

    void add(const QAudioBuffer &buffer); // sound as it's played
    QList<qreal> step();                  // the levels now, rising fast and falling gently
    void quieten();                       // let the levels fall to nothing
    void clear();
    // Where each band last peaked: held for a moment, then falling.
    const QList<qreal> &peaks() const { return m_peaks; }

private:
    void movePeaks();

    static constexpr int size = 4096;     // samples per measurement
    std::vector<float> m_samples = std::vector<float>(size, 0.0f);
    int m_write = 0;
    int m_rate = 48000;
    bool m_fresh = false;
    QList<qreal> m_levels = QList<qreal>(bandCount, 0.0);
    QList<qreal> m_peaks = QList<qreal>(bandCount, 0.0);
    std::vector<int> m_held = std::vector<int>(bandCount, 0); // pictures since the peak
};
