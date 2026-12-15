#pragma once
#include <stdint.h>
// Calls are synchronous and confined to the AppKit thread.
char *gr_call(const char *request);
void gr_release(char *response);
// Private, write-only path for the Settings secure field. Never routed via JSON.
void gr_key(int32_t action, const char *replacement);
