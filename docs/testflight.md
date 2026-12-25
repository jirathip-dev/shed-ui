# TestFlight

The workflow `testflight` on the GitHub copy of this repository builds the iOS app, signs it with Apple's cloud signing and,
when `upload` is on, sends it to TestFlight. It only starts by hand, from `main` or `staging`. `scripts/testflight.sh` holds the steps.

## Once, by the owner

1. At developer.apple.com, Identifiers: add the App Group `group.com.jirathip.shedui`. Apple's API cannot do this.
2. Start the workflow without `upload`. It registers `com.jirathip.shedui`, `.share` and `.widgets`, then stops because there is no app.
3. Under Identifiers, choose Configure beside App Groups on each of the three, and tick that group.
4. At appstoreconnect.apple.com, Apps, New App: platform iOS, name of your choice, language English (U.S.), bundle ID
   `com.jirathip.shedui`, SKU `shed-ui-ios`, full access. Under TestFlight, add yourself to an internal group.
5. Start the workflow with `upload`.

The environment `testflight` on GitHub only takes `main` and `staging`. The repository needs the secrets `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_KEY_P8`, an App Store Connect key with the Admin role.
That key only builds and uploads. [Notifications](phone.md#notifications) use another one, for Apple's push service.
