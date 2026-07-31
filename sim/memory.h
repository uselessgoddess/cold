// memory.h -- flat memory, MMIO device and a dependency-free ELF32 loader.
//
// The memory is one lazily-faulted allocation: the host OS only materialises
// the pages the program actually touches, so a 256 MiB window costs nothing.
#pragma once

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <map>
#include <stdexcept>
#include <string>
#include <vector>

namespace cold {

// ---------------------------------------------------------------------------
// MMIO device, mapped at kMmioBase
// ---------------------------------------------------------------------------
//   +0x00  W  putchar         write a byte to the console
//   +0x04  W  exit            stop the simulation, value = exit code
//   +0x08  W  region marker   1 = begin region of interest, 0 = end
//   +0x0C  R  cycle counter   low 32 bits of the simulated cycle count
static constexpr uint32_t kMmioBase = 0x1000'0000u;
static constexpr uint32_t kMmioSize = 0x0000'1000u;

// ---------------------------------------------------------------------------
// Memory
// ---------------------------------------------------------------------------
class Memory {
 public:
  Memory(uint32_t base, uint64_t size) : base_(base), size_(size), data_(size, 0) {}

  bool contains(uint32_t addr) const {
    return uint64_t(addr) >= base_ && uint64_t(addr) < base_ + size_;
  }

  uint32_t read32(uint32_t addr) const {
    uint32_t v;
    std::memcpy(&v, &data_[addr - base_], 4);
    return v;
  }

  void write32(uint32_t addr, uint32_t value, uint8_t be) {
    uint8_t *p = &data_[addr - base_];
    for (int i = 0; i < 4; i++) {
      if (be & (1u << i)) p[i] = uint8_t(value >> (8 * i));
    }
  }

  void write_bytes(uint32_t addr, const uint8_t *src, size_t n) {
    if (!contains(addr) || !contains(uint32_t(addr + n - 1))) {
      char msg[128];
      std::snprintf(msg, sizeof(msg),
                    "segment [0x%08x,0x%08x) does not fit in the memory window "
                    "[0x%08x,0x%08llx)",
                    addr, uint32_t(addr + n), base_,
                    (unsigned long long)(base_ + size_));
      throw std::runtime_error(msg);
    }
    std::memcpy(&data_[addr - base_], src, n);
  }

  uint32_t base() const { return base_; }
  uint64_t size() const { return size_; }

 private:
  uint32_t             base_;
  uint64_t             size_;
  std::vector<uint8_t> data_;
};

// ---------------------------------------------------------------------------
// ELF32 little-endian RISC-V loader
// ---------------------------------------------------------------------------
struct ElfImage {
  uint32_t                        entry = 0;
  std::map<std::string, uint32_t> symbols;
};

inline uint16_t rd16(const uint8_t *p) { return uint16_t(p[0] | (p[1] << 8)); }
inline uint32_t rd32(const uint8_t *p) {
  return uint32_t(p[0]) | (uint32_t(p[1]) << 8) | (uint32_t(p[2]) << 16) |
         (uint32_t(p[3]) << 24);
}

inline ElfImage load_elf(const std::string &path, Memory &mem) {
  std::FILE *f = std::fopen(path.c_str(), "rb");
  if (!f) throw std::runtime_error("cannot open " + path);
  std::fseek(f, 0, SEEK_END);
  long len = std::ftell(f);
  std::fseek(f, 0, SEEK_SET);
  std::vector<uint8_t> buf(size_t(len < 0 ? 0 : len));
  if (len > 0 && std::fread(buf.data(), 1, buf.size(), f) != buf.size()) {
    std::fclose(f);
    throw std::runtime_error("short read on " + path);
  }
  std::fclose(f);

  if (buf.size() < 52 || std::memcmp(buf.data(), "\x7f" "ELF", 4) != 0)
    throw std::runtime_error(path + " is not an ELF file");
  if (buf[4] != 1 || buf[5] != 1)
    throw std::runtime_error(path + " is not 32-bit little-endian");
  if (rd16(&buf[18]) != 243)
    throw std::runtime_error(path + " is not a RISC-V ELF (e_machine != 243)");

  ElfImage img;
  img.entry        = rd32(&buf[24]);
  uint32_t phoff   = rd32(&buf[28]);
  uint32_t shoff   = rd32(&buf[32]);
  uint16_t phentsz = rd16(&buf[42]);
  uint16_t phnum   = rd16(&buf[44]);
  uint16_t shentsz = rd16(&buf[46]);
  uint16_t shnum   = rd16(&buf[48]);

  for (uint16_t i = 0; i < phnum; i++) {
    const uint8_t *ph = &buf[phoff + uint32_t(i) * phentsz];
    if (rd32(ph) != 1) continue;  // PT_LOAD
    uint32_t offset = rd32(ph + 4);
    uint32_t paddr  = rd32(ph + 12);
    uint32_t filesz = rd32(ph + 16);
    uint32_t memsz  = rd32(ph + 20);
    if (memsz == 0) continue;
    if (filesz) mem.write_bytes(paddr, &buf[offset], filesz);
    // .bss is already zero: the memory starts cleared
  }

  // symbol table (optional, used for tohost / begin_signature / _start)
  for (uint16_t i = 0; i < shnum; i++) {
    const uint8_t *sh = &buf[shoff + uint32_t(i) * shentsz];
    if (rd32(sh + 4) != 2) continue;  // SHT_SYMTAB
    uint32_t       off   = rd32(sh + 16);
    uint32_t       size  = rd32(sh + 20);
    uint32_t       link  = rd32(sh + 24);
    uint32_t       esz   = rd32(sh + 36);
    const uint8_t *strsh = &buf[shoff + link * shentsz];
    uint32_t       stroff = rd32(strsh + 16);
    for (uint32_t o = 0; esz && o + esz <= size; o += esz) {
      const uint8_t *sym  = &buf[off + o];
      uint32_t       name = rd32(sym);
      uint32_t       val  = rd32(sym + 4);
      if (!name) continue;
      const char *s = reinterpret_cast<const char *>(&buf[stroff + name]);
      img.symbols[std::string(s)] = val;
    }
  }

  return img;
}

}  // namespace cold
