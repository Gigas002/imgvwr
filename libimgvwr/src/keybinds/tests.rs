use super::*;

const Q: Key = Key(0x71);
const BRACKETLEFT: Key = Key(0x5b);
const BRACKETRIGHT: Key = Key(0x5d);
const DELETE: Key = Key(0xffff);

#[test]
fn keybind_map_lookup_round_trip() {
    let map = KeybindMap::new(Q, BRACKETLEFT, BRACKETRIGHT, DELETE);
    assert_eq!(map.lookup(Q), Some(Action::Quit));
    assert_eq!(map.lookup(BRACKETLEFT), Some(Action::RotateLeft));
    assert_eq!(map.lookup(BRACKETRIGHT), Some(Action::RotateRight));
    assert_eq!(map.lookup(DELETE), Some(Action::DeleteFile));
}

#[test]
fn keybind_map_unknown_key_returns_none() {
    let map = KeybindMap::new(Q, BRACKETLEFT, BRACKETRIGHT, DELETE);
    assert_eq!(map.lookup(Key(0x7a)), None);
}

#[test]
fn a_key_bound_twice_does_the_last_action() {
    let map = KeybindMap::new(Q, Q, BRACKETRIGHT, DELETE);
    assert_eq!(map.lookup(Q), Some(Action::RotateLeft));
}
