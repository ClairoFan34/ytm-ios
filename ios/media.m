// What the system's Now Playing (Control Center, the lock screen, a car) needs beyond the
// metadata and buttons souvlaki does: calls, unplugged headphones, and time to act on a
// button pressed while the app is asleep. See src/media/ios.rs.

#import <AVFoundation/AVFoundation.h>
#import <MediaPlayer/MediaPlayer.h>
#import <UIKit/UIKit.h>

bool aeri_audio_session(void);

// Must match `Interruption` in src/media.rs.
enum { AeriBegan = 0, AeriEnded = 1, AeriEndedResume = 2, AeriOutputGone = 3, AeriRouted = 4 };

// Where the sound goes, kept up to date for the interface to read each frame: asking the
// session each time asks another process.
static _Atomic bool onAirPlay;
static _Atomic bool onBluetooth;
static _Atomic int latencyMs;

static void readRoute(void) {
    AVAudioSession *s = AVAudioSession.sharedInstance;
    bool airplay = false, bluetooth = false;
    for (AVAudioSessionPortDescription *port in s.currentRoute.outputs) {
        if ([port.portType isEqualToString:AVAudioSessionPortAirPlay]) airplay = true;
        if ([port.portType isEqualToString:AVAudioSessionPortBluetoothA2DP] || [port.portType isEqualToString:AVAudioSessionPortBluetoothLE]) bluetooth = true;
    }
    onAirPlay = airplay;
    onBluetooth = bluetooth;
    latencyMs = (int)(s.outputLatency * 1000);
}

bool aeri_on_airplay(void) { return onAirPlay; }
bool aeri_on_bluetooth(void) { return onBluetooth; }

// How far what's heard runs behind: about two seconds on AirPlay.
int aeri_output_latency_ms(void) { return latencyMs; }

void aeri_watch_audio(void (*tell)(int)) {
    readRoute();
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    NSOperationQueue *main = NSOperationQueue.mainQueue;
    // A call, an alarm or another app's sound.
    [center addObserverForName:AVAudioSessionInterruptionNotification object:nil queue:main usingBlock:^(NSNotification *n) {
        if ([n.userInfo[AVAudioSessionInterruptionTypeKey] unsignedIntegerValue] == AVAudioSessionInterruptionTypeBegan) {
            tell(AeriBegan);
            return;
        }
        BOOL resume = ([n.userInfo[AVAudioSessionInterruptionOptionKey] unsignedIntegerValue] & AVAudioSessionInterruptionOptionShouldResume) != 0;
        tell(resume ? AeriEndedResume : AeriEnded);
    }];
    // Headphones unplugged, or the car left.
    [center addObserverForName:AVAudioSessionRouteChangeNotification object:nil queue:main usingBlock:^(NSNotification *n) {
        readRoute();
        tell(AeriRouted);
        // The delay is known only once sound has started there.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ readRoute(); });
        if ([n.userInfo[AVAudioSessionRouteChangeReasonKey] unsignedIntegerValue] == AVAudioSessionRouteChangeReasonOldDeviceUnavailable) tell(AeriOutputGone);
    }];
    // The system's sound started over, and forgot the session's category.
    [center addObserverForName:AVAudioSessionMediaServicesWereResetNotification object:nil queue:main usingBlock:^(NSNotification *n) {
        aeri_audio_session();
    }];
}

// After an interruption the session is off, and sound can't start until it's on again.
bool aeri_audio_activate(void) {
    NSError *error = nil;
    BOOL ok = [AVAudioSession.sharedInstance setActive:YES error:&error];
    if (!ok) NSLog(@"aeri: audio session: %@", error);
    return ok;
}

// Keeps the app awake for a while in the background: a paused one is asleep again moments
// after a button wakes it, before the next song has loaded.
void aeri_background_time(void) {
    dispatch_block_t begin = ^{
        UIApplication *app = UIApplication.sharedApplication;
        if (app.applicationState != UIApplicationStateBackground) return;
        __block UIBackgroundTaskIdentifier task = UIBackgroundTaskInvalid;
        dispatch_block_t end = ^{
            if (task == UIBackgroundTaskInvalid) return;
            [app endBackgroundTask:task];
            task = UIBackgroundTaskInvalid;
        };
        task = [app beginBackgroundTaskWithName:@"media control" expirationHandler:end];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_SEC), dispatch_get_main_queue(), end);
    };
    if (NSThread.isMainThread) begin();
    else dispatch_async(dispatch_get_main_queue(), begin);
}

float aeri_volume(void) { return AVAudioSession.sharedInstance.outputVolume; }

// Only a slider of the system's own may turn the iPhone up or down, so one is kept out of
// sight and moved. It's for a computer that controls this iPhone (src/ui/aerilink.rs).
void aeri_set_volume(float v) {
    dispatch_async(dispatch_get_main_queue(), ^{
        static MPVolumeView *view;
        UIWindow *window = nil;
        for (UIScene *s in UIApplication.sharedApplication.connectedScenes) {
            if ([s isKindOfClass:UIWindowScene.class] && ((UIWindowScene *)s).windows.firstObject) window = ((UIWindowScene *)s).windows.firstObject;
        }
        if (!view) {
            view = [[MPVolumeView alloc] initWithFrame:CGRectMake(-2000, -2000, 100, 30)];
            view.userInteractionEnabled = NO;
            view.accessibilityElementsHidden = YES;
        }
        BOOL fresh = window && view.superview != window;
        if (fresh) [window addSubview:view];
        void (^set)(void) = ^{
            for (UIView *s in view.subviews) {
                if (![s isKindOfClass:UISlider.class]) continue;
                [(UISlider *)s setValue:v animated:NO];
                [(UISlider *)s sendActionsForControlEvents:UIControlEventValueChanged];
                return;
            }
            NSLog(@"aeri: no volume slider");
        };
        // A new one takes a moment to know how loud it is, and would go back to that.
        if (fresh) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(), set);
        else set();
    });
}
