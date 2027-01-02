# Patched presage

Copied from https://github.com/whisperfish/presage rev ce0802f902dfab4ab44111edef0e6a1b25cd0331 (AGPL-3.0, see LICENSE.md).

Grapevine's change: storage service sync records which contacts are in the phone's address book or have a nickname
(`ContentsStore::set_in_address_book` / `address_book`, table `grapevine_address_book`). When updating presage, copy the
new revision over these two crates and reapply that change.

Also: `Manager::create_group` (manager/registered.rs) creates a Signal group.

Also: `Manager::send_read_sync` (manager/registered.rs) tells the account's other devices what was read here.
