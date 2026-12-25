import AVFoundation

public struct Inlet: Sendable, Hashable {
    public let id: String
    public let name: String

    #if os(iOS)
        public static func all() -> [Inlet] {
            let session = AVAudioSession.sharedInstance()
            try? session.setCategory(.record, mode: .measurement, options: [.duckOthers, .allowBluetoothHFP])
            return (session.availableInputs ?? []).map { Inlet(id: $0.uid, name: $0.portName) }
        }

        static func use(_ wanted: [String]) throws {
            let known = AVAudioSession.sharedInstance().availableInputs ?? []
            let first = wanted.lazy.compactMap { id in known.first { $0.uid == id } }.first
            try AVAudioSession.sharedInstance().setPreferredInput(first)
        }
    #else
        public static func all() -> [Inlet] {
            let kinds: [AVCaptureDevice.DeviceType] = [.microphone, .external]
            let found = AVCaptureDevice.DiscoverySession(deviceTypes: kinds, mediaType: .audio, position: .unspecified)
            return found.devices.map { Inlet(id: $0.uniqueID, name: $0.localizedName) }
        }

        static func use(_ wanted: [String], in node: AVAudioInputNode) throws {
            guard let unit = node.audioUnit, var device = wanted.lazy.compactMap(number).first else { return }
            let size = UInt32(MemoryLayout<AudioDeviceID>.size)
            let kind = kAudioOutputUnitProperty_CurrentDevice
            guard AudioUnitSetProperty(unit, kind, kAudioUnitScope_Global, 0, &device, size) == noErr else {
                throw Trouble("The chosen microphone cannot be used")
            }
        }

        private static func number(_ id: String) -> AudioDeviceID? {
            var place = AudioObjectPropertyAddress(
                mSelector: kAudioHardwarePropertyTranslateUIDToDevice, mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            var name = id as CFString
            var device = AudioDeviceID(kAudioObjectUnknown)
            var size = UInt32(MemoryLayout<AudioDeviceID>.size)
            let named = UInt32(MemoryLayout<CFString>.size)
            let whole = AudioObjectID(kAudioObjectSystemObject)
            let told = withUnsafePointer(to: &name) {
                AudioObjectGetPropertyData(whole, &place, named, $0, &size, &device)
            }
            return told == noErr && device != kAudioObjectUnknown ? device : nil
        }
    #endif
}
