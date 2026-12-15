#include <Security/Security.h>

// Existing file-based login keychains predate LAContext. Turn off optional
// dialogs in this process too. This does not modify any keychain ACL or TCC.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
int GroundriseNoDialogs(void) {
    return SecKeychainSetUserInteractionAllowed(false);
}
#pragma clang diagnostic pop
