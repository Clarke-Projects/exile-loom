/* Private Linux fault injection for the patch QA runner. Not an app dependency. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int rename(const char *old_path, const char *new_path) {
    const char *target = getenv("EXILE_PATCH_FAULT_TARGET");
    if (target != NULL && strcmp(new_path, target) == 0) {
        const char *old_name = strrchr(old_path, '/');
        const char *new_name = strrchr(new_path, '/');
        if (old_name != NULL && new_name != NULL
            && old_name - old_path == new_name - new_path
            && memcmp(old_path, new_path, (size_t)(old_name - old_path)) == 0
            && strncmp(old_name + 1, ".poe2-reviewed-patch-preview-", sizeof(".poe2-reviewed-patch-preview-") - 1) == 0) {
            const size_t n = strlen(old_name);
            if (n >= 8 && strcmp(old_name + n - 8, ".staging") == 0) {
                static const char marker[] = "EXILE_QA: injected ENOSPC at the verified v3 publish rename\n";
                (void)write(STDERR_FILENO, marker, sizeof(marker) - 1);
                errno = ENOSPC;
                return -1;
            }
        }
    }
    int (*next_rename)(const char *, const char *) = dlsym(RTLD_NEXT, "rename");
    if (next_rename == NULL) {
        errno = ENOSYS;
        return -1;
    }
    return next_rename(old_path, new_path);
}
