// Embench brings its own assert (assert_beebs, which spins forever), and only
// includes this header out of habit. Ours stops instead of spinning, so that a
// benchmark that trips one fails the run rather than hitting --max-cycles.
#pragma once
#include "cold.h"
#define assert(cond) COLD_CHECK(cond)
