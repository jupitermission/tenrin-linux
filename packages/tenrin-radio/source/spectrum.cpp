#include "spectrum.h"

#include <QAudioFormat>
#include <algorithm>
#include <cmath>
#include <complex>
#include <numbers>

namespace {
using Complex = std::complex<float>;

// An in-place fast Fourier transform: from samples over time to how much
// of each frequency there is. The length must be a power of two.
void transform(std::vector<Complex> &a)
{
    const size_t n = a.size();
    for (size_t i = 1, j = 0; i < n; ++i) {
        size_t bit = n >> 1;
        for (; j & bit; bit >>= 1)
            j ^= bit;
        j ^= bit;
        if (i < j)
            std::swap(a[i], a[j]);
    }
    for (size_t len = 2; len <= n; len <<= 1) {
        const float angle = -2.0f * std::numbers::pi_v<float> / float(len);
        const Complex turn(std::cos(angle), std::sin(angle));
        for (size_t i = 0; i < n; i += len) {
            Complex w(1.0f, 0.0f);
            for (size_t k = 0; k < len / 2; ++k) {
                const Complex u = a[i + k], v = a[i + k + len / 2] * w;
                a[i + k] = u + v;
                a[i + k + len / 2] = u - v;
                w *= turn;
            }
        }
    }
}
} // namespace

void Spectrum::add(const QAudioBuffer &buffer)
{
    const QAudioFormat format = buffer.format();
    const int channels = format.channelCount();
    const int bytes = format.bytesPerSample();
    if (!buffer.isValid() || channels < 1 || bytes < 1)
        return;
    m_rate = format.sampleRate();
    const char *data = buffer.constData<char>();
    for (qsizetype frame = 0; frame < buffer.frameCount(); ++frame) {
        float sum = 0.0f;
        for (int c = 0; c < channels; ++c)
            sum += format.normalizedSampleValue(data + (frame * channels + c) * bytes);
        m_samples[m_write] = sum / float(channels);
        m_write = (m_write + 1) % size;
    }
    m_fresh = true;
}

QList<qreal> Spectrum::step()
{
    if (!m_fresh) // nothing new has played: fall, don't freeze
        return quieten(), m_levels;
    m_fresh = false;

    std::vector<Complex> a(size);
    for (int i = 0; i < size; ++i) {
        const float hann = 0.5f - 0.5f * std::cos(2.0f * std::numbers::pi_v<float> * float(i) / float(size - 1));
        a[i] = Complex(m_samples[(m_write + i) % size] * hann, 0.0f);
    }
    transform(a);

    // Bands spaced evenly by pitch (logarithmically) from 40 Hz to 16 kHz,
    // as the ear hears them.
    const double low = 40.0, high = std::min(16000.0, m_rate / 2.0);
    const double binWidth = double(m_rate) / size;
    for (int b = 0; b < bandCount; ++b) {
        const double from = low * std::pow(high / low, double(b) / bandCount);
        const double to = low * std::pow(high / low, double(b + 1) / bandCount);
        const int first = std::clamp(int(std::ceil(from / binWidth)), 1, size / 2 - 1);
        const int last = std::clamp(int(to / binWidth), 1, size / 2 - 1);
        float peak = 0.0f;
        for (int k = first; k <= last; ++k)
            peak = std::max(peak, std::abs(a[k]));
        if (first >= last) { // narrower than one measurement: between its two neighbours
            const double at = std::sqrt(from * to) / binWidth;
            const int below = std::clamp(int(at), 1, size / 2 - 2);
            const float part = float(std::clamp(at - below, 0.0, 1.0));
            peak = std::abs(a[below]) * (1.0f - part) + std::abs(a[below + 1]) * part;
        }
        // Loudness in decibels against a full-scale tone (the window halves
        // it), tilted up 3 dB an octave so the treble isn't always lower.
        const double centre = std::sqrt(from * to);
        const double db = 20.0 * std::log10(peak / (size / 4.0) + 1e-9) + 3.0 * std::log2(centre / 1000.0);
        const double level = std::clamp((db + 66.0) / 60.0, 0.0, 1.0);
        qreal &shown = m_levels[b];
        shown = level > shown ? shown * 0.3 + level * 0.7 : std::max(level, shown - 0.045);
    }
    movePeaks();
    return m_levels;
}

void Spectrum::quieten()
{
    for (qreal &level : m_levels)
        level = std::max(0.0, level - 0.045);
    movePeaks();
}

void Spectrum::movePeaks()
{
    for (int b = 0; b < bandCount; ++b) {
        if (m_levels[b] >= m_peaks[b]) {
            m_peaks[b] = m_levels[b];
            m_held[b] = 0;
        } else if (++m_held[b] > 14) { // about half a second, then faster and faster
            m_peaks[b] = std::max(m_levels[b], m_peaks[b] - 0.0025 * (m_held[b] - 14));
        }
    }
}

void Spectrum::clear()
{
    std::fill(m_samples.begin(), m_samples.end(), 0.0f);
    m_levels.fill(0.0);
    m_peaks.fill(0.0);
    m_fresh = false;
}
