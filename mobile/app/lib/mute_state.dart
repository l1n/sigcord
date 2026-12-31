// Mute and Deafen, as Discord's buttons have them: core's MuteState
// (crates/guild-core-calls/src/calls/mute.rs) for the phone, whose calls Dart
// drives. Deafening silences the call for us and turns our microphone off
// too; undeafening gives the microphone back as it was (still muted if we'd
// muted first); pressing Mute while deafened undeafens as well.

/// Our microphone and hearing in the call we're in. Each call starts with
/// both on (a stage's audience: muted).
class MuteState {
  MuteState({bool muted = false}) : _muted = muted;

  /// Our own mute: what the microphone goes back to on undeafening.
  bool _muted;
  bool _deafened = false;

  /// The microphone is off: muted, or deafened.
  bool get micOff => _muted || _deafened;

  /// Our own mute, under any deafen (what undeafening goes back to).
  bool get muted => _muted;

  /// We hear nothing of the call.
  bool get deafened => _deafened;

  /// Mute or unmute. Unmuting while deafened undeafens too; muting while
  /// deafened (a moderator asked us to) holds for after.
  void setMuted(bool muted) {
    _muted = muted;
    if (!muted) _deafened = false;
  }

  /// The Mute button: the microphone off if it's on, else on again (and
  /// hearing, if we were deafened).
  void toggleMute() => setMuted(!micOff);

  void setDeafened(bool deafened) => _deafened = deafened;

  /// The Deafen button.
  void toggleDeafen() => _deafened = !_deafened;

  MuteState copy() => MuteState(muted: _muted).._deafened = _deafened;

  /// What a call engine needs telling, going from this to [next]: the
  /// microphone off (`setMuted`) and deafened (`setDeafened`), each null
  /// if it didn't change.
  (bool?, bool?) changes(MuteState next) => (
        micOff != next.micOff ? next.micOff : null,
        _deafened != next._deafened ? next._deafened : null,
      );
}
