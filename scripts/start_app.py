"""How a script starts the app. None of them has a use for a login key, and on
a Mac the system would ask whoever sits there for a password."""
import sys

KEYCHAIN_REFUSED = """(version 1) (allow default) (deny mach-lookup
    (global-name "com.apple.SecurityServer") (global-name "com.apple.securityd")
    (global-name "com.apple.securityd.xpc") (global-name "com.apple.securityd.general")
    (global-name "com.apple.secd") (global-name "com.apple.authd"))"""


def command(binary, *words):
    """The app with these words, out of reach of the keychain. It keeps the
    process it is started as."""
    guard = ["/usr/bin/sandbox-exec", "-p", KEYCHAIN_REFUSED] if sys.platform == "darwin" else []
    return [*guard, binary, *words]
