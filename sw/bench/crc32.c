#include "bench.h"

#define BYTES  4096
#define ROUNDS 2

static uint8_t data[BYTES];

static uint32_t crc32_bitwise(const uint8_t *p, uint32_t n, uint32_t crc) {
  crc = ~crc;
  for (uint32_t i = 0; i < n; i++) {
    crc ^= p[i];
    for (int b = 0; b < 8; b++) {
      crc = (crc >> 1) ^ (0xEDB88320u & (uint32_t)(-(int32_t)(crc & 1u)));
    }
  }
  return ~crc;
}

int main(void) {
  bench_fill(data, BYTES, 0x12345678u);

  uint32_t crc = 0;
  cold_roi_begin();
  for (int r = 0; r < ROUNDS; r++) crc = crc32_bitwise(data, BYTES, crc);
  cold_roi_end();

  static const uint8_t nine[9] = {'1', '2', '3', '4', '5', '6', '7', '8', '9'};
  COLD_CHECK(crc32_bitwise(nine, 9, 0) == 0xCBF43926u);

  return bench_result("crc32", crc, 0xAADDC6B4u);
}
