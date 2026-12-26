#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
bool mikasa_register_image_picker(int32_t (*picker)(uint8_t *, size_t));
#ifdef __cplusplus
}
#endif
