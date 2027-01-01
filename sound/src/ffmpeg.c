/* One decoder of FFmpeg: packets go in, and samples of 16 bits come out, for one ear or
 * for two. */

#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <libavutil/mem.h>
#include <libswresample/swresample.h>

struct bathynomos_sound {
    AVCodecContext *codec;
    AVPacket *packet;
    AVFrame *frame;
    /* Brings all the channels to the ears, each at its place. */
    SwrContext *mixer;
    AVChannelLayout mixed;
    enum AVSampleFormat format;
    int mixed_rate;
    int rate;
    int ears;
    int16_t *samples;
    unsigned room;
};

void bathynomos_sound_close(struct bathynomos_sound *sound)
{
    avcodec_free_context(&sound->codec);
    av_packet_free(&sound->packet);
    av_frame_free(&sound->frame);
    swr_free(&sound->mixer);
    av_channel_layout_uninit(&sound->mixed);
    av_freep(&sound->samples);
    av_free(sound);
}

static int begin(struct bathynomos_sound *sound, const char *name, const uint8_t *about, int size)
{
    const AVCodec *codec = avcodec_find_decoder_by_name(name);
    if (!codec)
        return AVERROR_DECODER_NOT_FOUND;
    sound->codec = avcodec_alloc_context3(codec);
    sound->packet = av_packet_alloc();
    sound->frame = av_frame_alloc();
    if (!sound->codec || !sound->packet || !sound->frame)
        return AVERROR(ENOMEM);
    sound->codec->sample_rate = sound->rate;
    /* It would skip the start of the sound wherever it begins to decode. */
    sound->codec->flags2 |= AV_CODEC_FLAG2_SKIP_MANUAL;
    if (size > 0) {
        sound->codec->extradata = av_mallocz(size + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!sound->codec->extradata)
            return AVERROR(ENOMEM);
        memcpy(sound->codec->extradata, about, size);
        sound->codec->extradata_size = size;
    }
    return avcodec_open2(sound->codec, codec, NULL);
}

/* `about` is what the file tells of its sound to the decoder. NULL if it cannot be read. */
struct bathynomos_sound *bathynomos_sound_open(const char *name, int rate, const uint8_t *about,
                                               int size)
{
    av_log_set_level(AV_LOG_QUIET);
    struct bathynomos_sound *sound = av_mallocz(sizeof(*sound));
    if (!sound)
        return NULL;
    sound->rate = rate;
    if (begin(sound, name, about, size) < 0) {
        bathynomos_sound_close(sound);
        return NULL;
    }
    return sound;
}

/* The channels may change from a packet to the next. */
static int prepare(struct bathynomos_sound *sound)
{
    const AVFrame *frame = sound->frame;
    if (sound->mixer && frame->format == sound->format && frame->sample_rate == sound->mixed_rate
        && !av_channel_layout_compare(&frame->ch_layout, &sound->mixed))
        return 0;
    AVChannelLayout ears;
    av_channel_layout_default(&ears, sound->ears);
    int result = swr_alloc_set_opts2(&sound->mixer, &ears, AV_SAMPLE_FMT_S16, sound->rate,
                                     &frame->ch_layout, frame->format, frame->sample_rate, 0, NULL);
    if (result >= 0)
        result = swr_init(sound->mixer);
    if (result >= 0)
        result = av_channel_layout_copy(&sound->mixed, &frame->ch_layout);
    if (result < 0) {
        swr_free(&sound->mixer);
        return result;
    }
    sound->format = frame->format;
    sound->mixed_rate = frame->sample_rate;
    return 0;
}

static int mix(struct bathynomos_sound *sound, int count)
{
    const AVFrame *frame = sound->frame;
    if (!sound->ears)
        sound->ears = FFMIN(frame->ch_layout.nb_channels, 2);
    int result = prepare(sound);
    if (result < 0)
        return result;
    int most = swr_get_out_samples(sound->mixer, frame->nb_samples);
    if (most < 0)
        return most;
    size_t size = sizeof(*sound->samples) * sound->ears;
    int16_t *samples = av_fast_realloc(sound->samples, &sound->room, size * (count + most));
    if (!samples)
        return AVERROR(ENOMEM);
    sound->samples = samples;
    uint8_t *end = (uint8_t *)(samples + (size_t)count * sound->ears);
    return swr_convert(sound->mixer, &end, most, (const uint8_t **)frame->extended_data,
                       frame->nb_samples);
}

/* How many samples each ear gets from a packet, or what is wrong with it, under 0. They
 * stay there until the next packet, the ears in turn. */
int bathynomos_sound_decode(struct bathynomos_sound *sound, const uint8_t *data, int size,
                            const int16_t **samples, int *ears)
{
    sound->packet->data = (uint8_t *)data;
    sound->packet->size = size;
    int result = avcodec_send_packet(sound->codec, sound->packet);
    int count = 0;
    while (result >= 0) {
        result = avcodec_receive_frame(sound->codec, sound->frame);
        if (result >= 0) {
            result = mix(sound, count);
            count += FFMAX(result, 0);
        }
    }
    *samples = sound->samples;
    *ears = sound->ears;
    return result == AVERROR(EAGAIN) ? count : result;
}

/* What comes next does not follow what was decoded. */
void bathynomos_sound_reset(struct bathynomos_sound *sound)
{
    avcodec_flush_buffers(sound->codec);
    swr_free(&sound->mixer);
}
