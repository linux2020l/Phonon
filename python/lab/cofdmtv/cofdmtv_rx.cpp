// COFDMTV receiver as a command-line tool, for lab/compare.py only (not part of Phonon).
//
// Wraps the decoder of aicodix's assempix app (0BSD, Ahmet Inan); see cofdmtv_tx.cpp.
// The audio goes in one OFDM symbol at a time, as the app's audio callback feeds it; the
// pixel buffers the app draws its displays into are given but never looked at.
//
//   cofdmtv_rx IN.raw OUT.bin
//
// IN.raw: mono int16 little-endian at 8 kHz (the app's default). For every frame
// decoded, OUT.bin gets the 5380 payload bytes (the last frame wins) and stdout a line
// "frame MODE BITFLIPS CFO_HZ";
// BITFLIPS < 0 = the polar decoder's CRC failed. Exit 0 if a frame passed its CRC.
#include <cstdio>
#include <vector>
#define assert(expr)
#include "decoder.hh"

// STATUS_OKAY / _SYNC / _DONE ...: defined in decoder.hh.

int main(int argc, char **argv) {
	if (argc != 3) {
		std::fprintf(stderr, "usage: cofdmtv_rx IN.raw OUT.bin\n");
		return 2;
	}
	FILE *in = std::fopen(argv[1], "rb");
	if (!in) {
		std::fprintf(stderr, "cannot read %s\n", argv[1]);
		return 1;
	}
	auto *dec = new Decoder<8000>();
	std::vector<uint32_t> spectrum(640 * 64), spectrogram(640 * 64), constellation(64 * 64), peak(16);
	std::vector<int16_t> buf(1280 * 9 / 8);
	std::vector<uint8_t> payload(5380);
	bool ok = false;
	for (;;) {
		size_t n = std::fread(buf.data(), sizeof(int16_t), buf.size(), in);
		if (n == 0)
			break;
		for (size_t i = n; i < buf.size(); ++i)
			buf[i] = 0;  // the last piece padded with silence
		int status = dec->process(spectrum.data(), spectrogram.data(), constellation.data(),
			peak.data(), buf.data(), 0, 0);
		if (status == STATUS_DONE) {
			float cfo;
			int32_t mode;
			int8_t call[10] = {};
			dec->cached(&cfo, &mode, call);
			int flips = dec->fetch(payload.data());
			std::printf("frame %d %d %.1f\n", mode, flips, cfo);
			if (flips >= 0) {
				FILE *out = std::fopen(argv[2], "wb");
				if (out) {
					std::fwrite(payload.data(), 1, payload.size(), out);
					std::fclose(out);
					ok = true;
				}
			}
		}
	}
	std::fclose(in);
	delete dec;
	return ok ? 0 : 1;
}
