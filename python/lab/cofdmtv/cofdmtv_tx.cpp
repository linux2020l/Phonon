// COFDMTV transmitter as a command-line tool, for lab/compare.py only (not part of Phonon).
//
// Wraps the encoder of aicodix's shredpix app (0BSD, Ahmet Inan), whose sources
// bench_cofdmtv.py fetches into the repository's ignored lab/ folder. The app's own JNI
// file (native-lib.cpp) is replaced by this main(): same calls, files instead of Java.
//
//   cofdmtv_tx OUT.raw MODE CARRIER_HZ PAYLOAD.bin
//
// MODE 6-13 (the app's modes), CARRIER_HZ the centre frequency (the app's default 1500),
// PAYLOAD.bin up to 5380 bytes (padded with zeros, as the app does). OUT.raw: mono int16
// little-endian at 8 kHz (the app's default rate, where its encoder
// runs 4 PAPR-reduction passes instead of 1 at 48 kHz), the whole transmission.
#include <cstdio>
#include <cstdlib>
#include <vector>
#define assert(expr)
#include "encoder.hh"

int main(int argc, char **argv) {
	if (argc != 5) {
		std::fprintf(stderr, "usage: cofdmtv_tx OUT.raw MODE CARRIER_HZ PAYLOAD.bin\n");
		return 2;
	}
	int mode = std::atoi(argv[2]), carrier = std::atoi(argv[3]);
	if (mode < 6 || mode > 13) {
		std::fprintf(stderr, "mode %d: only 6-13\n", mode);
		return 2;
	}
	std::vector<uint8_t> payload(5380, 0);
	FILE *in = std::fopen(argv[4], "rb");
	if (!in) {
		std::fprintf(stderr, "cannot read %s\n", argv[4]);
		return 1;
	}
	size_t n = std::fread(payload.data(), 1, payload.size(), in);
	bool too_big = std::fgetc(in) != EOF;
	std::fclose(in);
	if (too_big) {
		std::fprintf(stderr, "payload over 5380 bytes\n");
		return 1;
	}
	// Encoder<8000> holds large arrays: on the heap, not the 1 MB stack.
	auto *enc = new Encoder<8000>();
	const int8_t call[10] = "N0CALL";
	enc->configure(payload.data(), call, mode, carrier, 0, false);
	// One OFDM symbol + guard per produce(): 1280 + 160 samples at 8 kHz.
	std::vector<int16_t> buf(1280 * 9 / 8);
	FILE *out = std::fopen(argv[1], "wb");
	if (!out) {
		std::fprintf(stderr, "cannot write %s\n", argv[1]);
		return 1;
	}
	while (enc->produce(buf.data(), 0))
		std::fwrite(buf.data(), sizeof(int16_t), buf.size(), out);
	std::fclose(out);
	delete enc;
	std::fprintf(stderr, "%zu payload bytes, mode %d\n", n, mode);
	return 0;
}
