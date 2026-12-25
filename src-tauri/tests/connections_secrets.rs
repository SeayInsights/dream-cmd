// The secret lookup of ADR 0023 (decisions 7, 8 and 9): a connection holds a reference such as `keychain:notion` or
// `env:NOTION_TOKEN`; a `SecretProvider` turns it into the value for one call. What hurts if it is wrong is a lookup that
// quietly answers something else (a default, an older value, an empty string) or one that puts the value, or the store's
// own words, into an error. The keychain tests use keyring-core's in-memory store, so they run the same on every OS;
// one ignored test runs against the real store of the machine.

use std::sync::Arc;

use dream_command_lib::connections::{
    EnvProvider, KeychainProvider, Reason, SecretError, SecretProvider, Secrets, KEYCHAIN_SERVICE,
};
use keyring_core::{mock, CredentialStore, Entry, Error as KeyError};

fn mock_store() -> Arc<CredentialStore> {
    mock::Store::new().expect("a mock store")
}

/// The same entry the provider reads, so a test can make the next call to it fail.
fn fail_next(store: &Arc<CredentialStore>, name: &str, error: KeyError) {
    let entry = Entry::new_in_store(store, KEYCHAIN_SERVICE, name).expect("an entry");
    let cred: &mock::Cred = entry.as_any().downcast_ref().expect("a mock credential");
    cred.set_error(error);
}

fn unavailable(reference: &str, reason: Reason) -> SecretError {
    SecretError::Unavailable { reference: reference.to_string(), reason }
}

#[test]
fn an_environment_reference_reads_a_set_variable_and_nothing_else() {
    let provider = EnvProvider;
    std::env::set_var("DC_SECRETS_TEST_SET", "s3cret-value");
    std::env::set_var("DC_SECRETS_TEST_EMPTY", "");
    std::env::remove_var("DC_SECRETS_TEST_MISSING");

    let value = provider.resolve("env:DC_SECRETS_TEST_SET").unwrap();
    assert_eq!(value.expose(), "s3cret-value");
    assert_eq!(provider.exists("env:DC_SECRETS_TEST_SET"), Ok(true));

    // No variable and an empty one are both "not there": there is no default and no empty string to hand on.
    for name in ["DC_SECRETS_TEST_MISSING", "DC_SECRETS_TEST_EMPTY"] {
        let reference = format!("env:{name}");
        let reason = if name.ends_with("EMPTY") { Reason::Empty } else { Reason::NotThere };
        assert_eq!(provider.resolve(&reference).unwrap_err(), unavailable(&reference, reason));
        assert_eq!(provider.exists(&reference), Ok(false));
    }

    // Anything that is not an environment variable's name is refused before the environment is asked.
    for bad in ["env:", "env:1ABC", "env:HAS SPACE", "env:A=B", "env:A\u{0}B", &format!("env:{}", "A".repeat(129))] {
        assert!(matches!(provider.resolve(bad), Err(SecretError::BadReference(_))), "{bad:?}");
        assert!(matches!(provider.exists(bad), Err(SecretError::BadReference(_))), "{bad:?}");
    }
}

#[test]
fn a_keychain_reference_reads_what_was_stored_and_the_store_can_be_asked_without_reading() {
    let provider = KeychainProvider::in_store(mock_store());
    assert_eq!(provider.exists("keychain:notion"), Ok(false));
    assert_eq!(
        provider.resolve("keychain:notion").unwrap_err(),
        unavailable("keychain:notion", Reason::NotThere)
    );

    provider.store("notion", "tok-123").unwrap();
    assert_eq!(provider.exists("keychain:notion"), Ok(true));
    assert_eq!(provider.resolve("keychain:notion").unwrap().expose(), "tok-123");

    // Storing again replaces; removing leaves nothing behind, and removing what is not there is not an error.
    provider.store("notion", "tok-456").unwrap();
    assert_eq!(provider.resolve("keychain:notion").unwrap().expose(), "tok-456");
    provider.remove("notion").unwrap();
    provider.remove("notion").unwrap();
    assert_eq!(provider.exists("keychain:notion"), Ok(false));

    // More than a token or a key ever is: refused before the store is asked, and exactly the cap is taken.
    let over = "x".repeat(8 * 1024 + 1);
    assert!(matches!(provider.store("big", &over), Err(SecretError::Unavailable { reason: Reason::TooLong, .. })));
    assert_eq!(provider.exists("keychain:big"), Ok(false));
    provider.store("big", &over[1..]).unwrap();
    assert_eq!(provider.resolve("keychain:big").unwrap().expose().len(), 8 * 1024);

    // An empty secret is not stored, and a name that cannot be an entry is refused for every operation.
    assert!(matches!(provider.store("notion", ""), Err(SecretError::Unavailable { reason: Reason::Empty, .. })));
    assert_eq!(provider.exists("keychain:notion"), Ok(false));
    for bad in ["", "a b", "../x", "a/b", "a\u{0}b", &"a".repeat(129)] {
        assert!(matches!(provider.store(bad, "v"), Err(SecretError::BadReference(_))), "{bad:?}");
        assert!(matches!(provider.remove(bad), Err(SecretError::BadReference(_))), "{bad:?}");
        let reference = format!("keychain:{bad}");
        assert!(matches!(provider.resolve(&reference), Err(SecretError::BadReference(_))), "{bad:?}");
        assert!(matches!(provider.exists(&reference), Err(SecretError::BadReference(_))), "{bad:?}");
    }
}

#[test]
fn a_lookup_that_fails_fails_the_call_with_no_fallback_and_without_the_stores_words() {
    let store = mock_store();
    let provider = KeychainProvider::in_store(store.clone());
    provider.store("notion", "the-real-token").unwrap();
    // The same name is set in the environment: a failed keychain lookup must not turn into this.
    std::env::set_var("notion", "from-the-environment");

    // A locked store, a failing platform and an entry that cannot be read all say "unavailable", and each carries the
    // reason in our words. What the store itself said is never passed on: here it is the secret itself.
    let cases = [
        (KeyError::NoStorageAccess(Box::new(std::io::Error::other("the-real-token"))), Reason::Locked),
        (KeyError::PlatformFailure(Box::new(std::io::Error::other("the-real-token"))), Reason::Unreadable),
        (KeyError::Invalid("the-real-token".to_string(), "the-real-token".to_string()), Reason::Unreadable),
        (KeyError::BadStoreFormat("the-real-token".to_string()), Reason::Unreadable),
        (KeyError::NoDefaultStore, Reason::NoStore),
    ];
    for (error, reason) in cases {
        fail_next(&store, "notion", error);
        let failed = provider.resolve("keychain:notion").unwrap_err();
        assert_eq!(failed, unavailable("keychain:notion", reason));
        let shown = format!("{failed} / {failed:?}");
        assert!(!shown.contains("the-real-token") && !shown.contains("from-the-environment"), "{shown}");

        // The next call is the one that works again: nothing was cached or lost.
        assert_eq!(provider.resolve("keychain:notion").unwrap().expose(), "the-real-token");
    }

    // `exists` cannot tell "not there" from "cannot look" when the store will not answer, so it says it cannot.
    fail_next(&store, "notion", KeyError::NoStorageAccess(Box::new(std::io::Error::other("locked"))));
    assert_eq!(provider.exists("keychain:notion"), Err(unavailable("keychain:notion", Reason::Locked)));

    // A stored value that is not text is not handed on as something else.
    let entry = Entry::new_in_store(&store, KEYCHAIN_SERVICE, "binary").unwrap();
    entry.set_secret(&[0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(provider.resolve("keychain:binary").unwrap_err(), unavailable("keychain:binary", Reason::NotText));
}

#[test]
fn the_scheme_of_a_reference_chooses_the_provider_and_an_unknown_one_is_refused() {
    let store = mock_store();
    let keychain = KeychainProvider::in_store(store);
    keychain.store("notion", "from-the-keychain").unwrap();
    std::env::set_var("DC_SECRETS_TEST_ROUTED", "from-the-environment");
    let secrets = Secrets::empty().with("env", Box::new(EnvProvider)).with("keychain", Box::new(keychain));

    assert_eq!(secrets.resolve("keychain:notion").unwrap().expose(), "from-the-keychain");
    assert_eq!(secrets.resolve("env:DC_SECRETS_TEST_ROUTED").unwrap().expose(), "from-the-environment");
    assert_eq!(secrets.exists("keychain:notion"), Ok(true));
    assert_eq!(secrets.exists("keychain:other"), Ok(false));

    // A manager's form, no scheme at all, an empty scheme and a scheme with a capital are not read by anything here.
    for reference in ["op://vault/item/field", "notion", ":notion", "Env:DC_SECRETS_TEST_ROUTED", ""] {
        assert!(matches!(secrets.resolve(reference), Err(SecretError::BadReference(_))), "{reference:?}");
        assert!(matches!(secrets.exists(reference), Err(SecretError::BadReference(_))), "{reference:?}");
    }
    // The text of a refusal names the scheme and never anything after it.
    let refused = secrets.resolve("op://vault/item/field").unwrap_err().to_string();
    assert!(refused.contains("op") && !refused.contains("vault"), "{refused}");
}

#[test]
fn a_value_does_not_show_itself_when_printed() {
    let provider = KeychainProvider::in_store(mock_store());
    provider.store("notion", "very-secret-token").unwrap();
    let value = provider.resolve("keychain:notion").unwrap();
    assert_eq!(value.expose(), "very-secret-token");
    let printed = format!("{value:?} {value:#?}");
    assert!(!printed.contains("very-secret-token"), "{printed}");
}

#[test]
fn the_store_stays_closed_until_this_process_unlocks_it() {
    let provider = KeychainProvider::in_store(mock_store());
    provider.store("notion", "tok-locked").unwrap();
    provider.lock();
    assert!(!provider.is_unlocked());
    assert_eq!(provider.resolve("keychain:notion").unwrap_err(), unavailable("keychain:notion", Reason::Locked));
    assert_eq!(provider.exists("keychain:notion"), Err(unavailable("keychain:notion", Reason::Locked)));
    // Putting a secret in does not open the store. The owner is present for that write.
    provider.store("other", "also").unwrap();
    assert_eq!(provider.resolve("keychain:other").unwrap_err(), unavailable("keychain:other", Reason::Locked));
    provider.unlock();
    assert_eq!(provider.resolve("keychain:notion").unwrap().expose(), "tok-locked");
    assert_eq!(provider.resolve("keychain:other").unwrap().expose(), "also");
}

#[test]
fn a_vault_token_is_held_for_this_process_and_taken_out_of_the_store() {
    let store = mock_store();
    let provider = KeychainProvider::in_store(store.clone());
    provider.store("bws-access-token", "machine-token").unwrap();
    let durable = Entry::new_in_store(&store, KEYCHAIN_SERVICE, "bws-access-token").unwrap();
    assert!(matches!(durable.get_password(), Err(KeyError::NoEntry)));
    assert_eq!(provider.resolve("keychain:bws-access-token").unwrap().expose(), "machine-token");
    assert_eq!(provider.exists("keychain:bws-access-token"), Ok(true));

    // A token left in the store by an older version is moved into this process on the first read.
    let leftover = Entry::new_in_store(&store, KEYCHAIN_SERVICE, "op-service-account-token").unwrap();
    leftover.set_password("ops_token").unwrap();
    assert_eq!(provider.resolve("keychain:op-service-account-token").unwrap().expose(), "ops_token");
    assert!(matches!(leftover.get_password(), Err(KeyError::NoEntry)));
    provider.lock();
    provider.unlock();
    assert_eq!(provider.resolve("keychain:op-service-account-token").unwrap_err(), unavailable("keychain:op-service-account-token", Reason::NotThere));

    provider.set_scope("pabc");
    provider.store("op-service-account-token", "work-token").unwrap();
    let scoped = Entry::new_in_store(&store, KEYCHAIN_SERVICE, "pabc.op-service-account-token").unwrap();
    assert!(matches!(scoped.get_password(), Err(KeyError::NoEntry)));
    assert_eq!(provider.resolve("keychain:op-service-account-token").unwrap().expose(), "work-token");
    provider.remove("op-service-account-token").unwrap();
    assert_eq!(provider.exists("keychain:op-service-account-token"), Ok(false));
}

// The real store of this machine (Windows Credential Manager, the macOS Keychain or the Secret Service), the one thing
// the in-memory store cannot show. It writes and then deletes one entry of its own, so it is ignored by default:
//   cargo test --test connections_secrets -- --ignored
#[test]
#[ignore = "writes one temporary entry to the operating system's credential store"]
fn the_operating_systems_store_round_trips_a_secret() {
    let provider = KeychainProvider::native().expect("this machine has a credential store");
    let name = format!("dream-command-test-{}", std::process::id());
    let secret = "s3cret-\u{e9}\u{4e16}\u{754c}-".to_string() + &"x".repeat(900);

    provider.store(&name, &secret).unwrap();
    provider.unlock();
    let reference = format!("keychain:{name}");
    let read = provider.resolve(&reference);
    let exists = provider.exists(&reference);
    provider.remove(&name).unwrap();

    assert_eq!(read.unwrap().expose(), secret);
    assert_eq!(exists, Ok(true));
    assert_eq!(provider.exists(&reference), Ok(false));
}
