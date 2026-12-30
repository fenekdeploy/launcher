/*
 * The functions of discord-rpc 3.3.0 (discord_rpc.h, discord_register.h), which tells the
 * Discord program of a computer what is played. A phone has no such program, so this one
 * stands in for a mod that needs the library to start and says nothing to anyone.
 */
#define SHOWN __attribute__((visibility("default")))

SHOWN void Discord_Initialize(const char *application, void *handlers, int register_it,
                              const char *steam) {}
SHOWN void Discord_Shutdown(void) {}
SHOWN void Discord_RunCallbacks(void) {}
SHOWN void Discord_UpdateConnection(void) {}
SHOWN void Discord_UpdatePresence(const void *presence) {}
SHOWN void Discord_ClearPresence(void) {}
SHOWN void Discord_Respond(const char *user, int reply) {}
SHOWN void Discord_UpdateHandlers(void *handlers) {}
SHOWN void Discord_Register(const char *application, const char *command) {}
SHOWN void Discord_RegisterSteamGame(const char *application, const char *steam) {}
