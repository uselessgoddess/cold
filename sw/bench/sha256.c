// sha256 -- rotates, shifts and a 64-round body with eight live variables.
//
// The compression function has more independent work in flight than the CRC
// does and needs most of the register file to hold it, so this is where a
// variant that widens issue or improves forwarding should show up. It is also
// real SHA-256, checked against the published digest of "abc" before the
// benchmark reports anything.
#include "bench.h"

#define BYTES 4096

static uint8_t data[BYTES];

static const uint32_t K[64] = {
    0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u,
    0x923f82a4u, 0xab1c5ed5u, 0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u,
    0x72be5d74u, 0x80deb1feu, 0x9bdc06a7u, 0xc19bf174u, 0xe49b69c1u, 0xefbe4786u,
    0x0fc19dc6u, 0x240ca1ccu, 0x2de92c6fu, 0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau,
    0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u, 0xc6e00bf3u, 0xd5a79147u,
    0x06ca6351u, 0x14292967u, 0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu, 0x53380d13u,
    0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u, 0xa2bfe8a1u, 0xa81a664bu,
    0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u,
    0x19a4c116u, 0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au,
    0x5b9cca4fu, 0x682e6ff3u, 0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u,
    0x90befffau, 0xa4506cebu, 0xbef9a3f7u, 0xc67178f2u,
};

static uint32_t ror(uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }

static void sha256_block(uint32_t h[8], const uint8_t *p) {
  uint32_t w[64];
  for (int i = 0; i < 16; i++) {
    w[i] = ((uint32_t)p[i * 4] << 24) | ((uint32_t)p[i * 4 + 1] << 16) |
           ((uint32_t)p[i * 4 + 2] << 8) | (uint32_t)p[i * 4 + 3];
  }
  for (int i = 16; i < 64; i++) {
    uint32_t s0 = ror(w[i - 15], 7) ^ ror(w[i - 15], 18) ^ (w[i - 15] >> 3);
    uint32_t s1 = ror(w[i - 2], 17) ^ ror(w[i - 2], 19) ^ (w[i - 2] >> 10);
    w[i] = w[i - 16] + s0 + w[i - 7] + s1;
  }

  uint32_t a = h[0], b = h[1], c = h[2], d = h[3];
  uint32_t e = h[4], f = h[5], g = h[6], hh = h[7];
  for (int i = 0; i < 64; i++) {
    uint32_t S1 = ror(e, 6) ^ ror(e, 11) ^ ror(e, 25);
    uint32_t ch = (e & f) ^ (~e & g);
    uint32_t t1 = hh + S1 + ch + K[i] + w[i];
    uint32_t S0 = ror(a, 2) ^ ror(a, 13) ^ ror(a, 22);
    uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
    uint32_t t2 = S0 + maj;
    hh = g;
    g = f;
    f = e;
    e = d + t1;
    d = c;
    c = b;
    b = a;
    a = t1 + t2;
  }
  h[0] += a;
  h[1] += b;
  h[2] += c;
  h[3] += d;
  h[4] += e;
  h[5] += f;
  h[6] += g;
  h[7] += hh;
}

// The message is padded in a scratch buffer rather than in place, because the
// benchmark hashes the same bytes several times over.
static void sha256(const uint8_t *msg, uint32_t n, uint32_t out[8]) {
  static uint8_t tail[128];
  uint32_t       h[8] = {0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
                         0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u};

  uint32_t full = n / 64;
  for (uint32_t i = 0; i < full; i++) sha256_block(h, msg + i * 64);

  uint32_t rest = n - full * 64;
  for (uint32_t i = 0; i < rest; i++) tail[i] = msg[full * 64 + i];
  tail[rest++] = 0x80;
  uint32_t tail_len = (rest <= 56) ? 64 : 128;
  for (uint32_t i = rest; i < tail_len; i++) tail[i] = 0;

  uint32_t bits = n * 8u;
  tail[tail_len - 4] = (uint8_t)(bits >> 24);
  tail[tail_len - 3] = (uint8_t)(bits >> 16);
  tail[tail_len - 2] = (uint8_t)(bits >> 8);
  tail[tail_len - 1] = (uint8_t)bits;
  for (uint32_t i = 0; i < tail_len; i += 64) sha256_block(h, tail + i);

  for (int i = 0; i < 8; i++) out[i] = h[i];
}

int main(void) {
  bench_fill(data, BYTES, 0x9e3779b9u);

  // real SHA-256, or this benchmark is just a shuffle of bits that happens to
  // be reproducible
  uint32_t abc[8];
  sha256((const uint8_t *)"abc", 3, abc);
  COLD_CHECK(abc[0] == 0xba7816bfu && abc[7] == 0xf20015adu);

  uint32_t digest[8];
  uint32_t sum = 0;
  cold_roi_begin();
  sha256(data, BYTES, digest);
  // chain a second hash over the first digest, so the second block's input
  // depends on the first one's output and nothing can be hoisted
  for (int i = 0; i < 8; i++) data[i] ^= (uint8_t)digest[i];
  sha256(data, BYTES, digest);
  cold_roi_end();

  for (int i = 0; i < 8; i++) sum = bench_fold(sum, digest[i]);
  return bench_result("sha256", sum, 0xC07A04F2u);
}
