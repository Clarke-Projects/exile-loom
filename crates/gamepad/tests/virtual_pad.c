/* Local in-process QA only. No uinput, kernel devices, or system injection. */
#include <SDL3/SDL.h>
#include <stdint.h>

static SDL_JoystickID id;
static SDL_Joystick *js;

int fixture_existing_gamepads(void) {
    int count = 0;
    SDL_JoystickID *ids = SDL_GetGamepads(&count);
    if (!ids) return -1;
    SDL_free(ids);
    return count;
}

bool fixture_attach(void) {
    SDL_VirtualJoystickDesc desc;
    SDL_INIT_INTERFACE(&desc);
    desc.type = SDL_JOYSTICK_TYPE_GAMEPAD;
    desc.nbuttons = 15;  /* contiguous SDL standard button indexes 0 through 14 */
    desc.button_mask = 0x7fffu;
    desc.naxes = SDL_GAMEPAD_AXIS_COUNT;
    desc.axis_mask = (1u << SDL_GAMEPAD_AXIS_COUNT) - 1u;
    desc.name = "Demon Magus In-Process QA";
    id = SDL_AttachVirtualJoystick(&desc);
    if (!id || !SDL_IsGamepad(id)) return false;
    js = SDL_OpenJoystick(id);
    return js != NULL;
}

bool fixture_set(int button, bool down) {
    return js && SDL_SetJoystickVirtualButton(js, button, down);
}

bool fixture_detach(void) {
    if (js) SDL_CloseJoystick(js);
    js = NULL;
    if (!id) return false;
    const bool success = SDL_DetachVirtualJoystick(id);
    id = 0;
    return success;
}

int fixture_abi_version(void) { return SDL_GetVersion(); }
uint32_t fixture_any_gamepad_subsystem(void) {
    return SDL_WasInit(SDL_INIT_GAMEPAD | SDL_INIT_JOYSTICK);
}
