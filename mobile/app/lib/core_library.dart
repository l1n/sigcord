// The one way to open core's library (mobile/rust/guild-ffi), for every
// file that looks functions up in it.

import 'dart:ffi';
import 'dart:io';

DynamicLibrary coreLibrary() => Platform.isAndroid
    ? DynamicLibrary.open('libguild_ffi.so')
    // iOS: linked statically into Runner, with what's named in
    // ios/Flutter/Rust.xcconfig alone: a function looked up here and not
    // named there is in no iPhone's app (test/ios_library_test.dart).
    : Platform.isIOS
        ? DynamicLibrary.process()
        // `flutter test`, by its file: on a Mac the process finds what any
        // file opened before, and on Linux it doesn't.
        : DynamicLibrary.open(hostLibrary);

/// The host library's path under `flutter test` (the app ships only on
/// Android and iOS, so any other platform is a test run): SG_FFI_HOST_LIB,
/// which ./dev test-all builds and sets, else a debug build of it.
String get hostLibrary =>
    Platform.environment['SG_FFI_HOST_LIB'] ??
    '${Directory.current.path}/../rust/target/debug/libguild_ffi.${Platform.isMacOS ? 'dylib' : 'so'}';
