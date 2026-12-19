import SwiftUI

let museBlue = Color(red: 8 / 255, green: 102 / 255, blue: 1)

@main struct MuseWatchApp: App {
    @StateObject private var model = Model()
    var body: some Scene {
        WindowGroup { Home().environmentObject(model).tint(museBlue) }
    }
}

struct Home: View {
    @EnvironmentObject var model: Model
    @AppStorage("gmail") private var gmail = Model.gmail
    @State private var password = ""
    @AppStorage("muse") private var muse = Model.muse
    @AppStorage("full") private var full = false
    @State private var text = ""

    private var watchText: String {
        switch model.watch {
        case .searching: "Looking for your watch"
        case .connected: "Connected"
        case .bluetoothOff: "Bluetooth is off"
        case .denied: "Allow Bluetooth in Settings"
        case .noFirmware: "Watch found, but not the FMC firmware"
        }
    }

    var body: some View {
        Form {
            Section {
                VStack(spacing: 14) {
                    Circle().fill(museBlue.opacity(model.watch == .connected ? 1 : 0.3)).frame(width: 96, height: 96)
                        .overlay(Image(systemName: "mic.fill").font(.system(size: 38)).foregroundStyle(.white))
                        .accessibilityHidden(true)
                    Text(watchText).font(.headline)
                    if !model.status.isEmpty { Text(model.status).foregroundStyle(.secondary).multilineTextAlignment(.center) }
                }
                .frame(maxWidth: .infinity).padding(.vertical, 8)
            }
            .listRowBackground(Color.clear)

            Section("Gmail") {
                if model.signedIn {
                    Text(gmail)
                    Button("Sign Out", role: .destructive) { model.signOut() }
                } else {
                    field("Gmail address", $gmail)
                    SecureField("App password", text: $password)
                    Button("Sign In") { let p = password; password = ""; Task { await model.signIn(p) } }
                        .disabled(password.filter { !$0.isWhitespace }.count < 16 || model.busy)
                    SwiftUI.Link("Create an app password", destination: URL(string: "https://myaccount.google.com/apppasswords")!)
                }
            }
            Section("Muse") {
                field("Muse's email address", $muse)
                HStack {
                    TextField("Send a test", text: $text)
                    Button { let t = text; text = ""; Task { await model.send(t) } } label: { Image(systemName: "arrow.up.circle.fill").font(.title2) }
                        .accessibilityLabel("Send")
                        .disabled(text.trimmingCharacters(in: .whitespaces).isEmpty || !model.signedIn || model.busy)
                }
            }
            Section {
                Toggle("Full replies on the watch", isOn: $full)
            } footer: {
                Text("Reads the \u{201C}Watch reply\u{201D} emails Muse sends you.")
            }
        }
        .task { await model.allowSpeech() }
    }

    private func field(_ title: String, _ value: Binding<String>) -> some View {
        TextField(title, text: value).autocorrectionDisabled()
        #if os(iOS)
            .textInputAutocapitalization(.never)
        #endif
    }
}
