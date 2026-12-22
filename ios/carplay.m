// The car's screen, over CarPlay: Home, Library and Downloads as tabs, the lists they
// open, the queue and Now Playing. src/ui/car.rs says what's in the lists, as JSON
// (`State` there), and is told what's tapped (`Event`); both sides keep to its names.
#import <CarPlay/CarPlay.h>
#import <UIKit/UIKit.h>
#include <stdint.h>

void aeri_car_event(const char *event);

static void tell(id event) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:event options:NSJSONWritingFragmentsAllowed error:nil];
    NSString *text = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
    if (text) aeri_car_event(text.UTF8String);
}

// An event about a list or a row, which goes by the JSON it came as.
static void tellOf(NSString *event, NSString *json) {
    aeri_car_event([NSString stringWithFormat:@"{\"%@\":%@}", event, json].UTF8String);
}

// ---- Covers ----

// Cut to a square (a circle for an artist) at the size the car wants, once per picture.
static UIImage *fitted(UIImage *image, BOOL round) {
    CGSize size = CPListItem.maximumImageSize;
    if (size.width <= 0 || image.size.width <= 0 || image.size.height <= 0) return image;
    UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat preferredFormat];
    format.scale = 3;
    return [[[UIGraphicsImageRenderer alloc] initWithSize:size format:format] imageWithActions:^(UIGraphicsImageRendererContext *c) {
        CGRect all = {CGPointZero, size};
        [(round ? [UIBezierPath bezierPathWithOvalInRect:all] : [UIBezierPath bezierPathWithRoundedRect:all cornerRadius:size.width * 0.08]) addClip];
        CGFloat scale = MAX(size.width / image.size.width, size.height / image.size.height);
        CGSize whole = CGSizeMake(image.size.width * scale, image.size.height * scale);
        [image drawInRect:CGRectMake((size.width - whole.width) / 2, (size.height - whole.height) / 2, whole.width, whole.height)];
    }];
}

// A symbol in the middle of the same square as a cover, so the titles line up.
static UIImage *symbolImage(NSString *name) {
    CGSize size = CPListItem.maximumImageSize;
    UIImage *symbol = [UIImage systemImageNamed:name withConfiguration:[UIImageSymbolConfiguration configurationWithPointSize:size.height * 0.45 weight:UIImageSymbolWeightSemibold]];
    if (!symbol || size.width <= 0) return symbol;
    UIImage * (^drawn)(UIColor *, UIUserInterfaceStyle) = ^(UIColor *color, UIUserInterfaceStyle style) {
        UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat formatForTraitCollection:[UITraitCollection traitCollectionWithUserInterfaceStyle:style]];
        format.scale = 3;
        UIImage *tinted = [symbol imageWithTintColor:color renderingMode:UIImageRenderingModeAlwaysOriginal];
        return [[[UIGraphicsImageRenderer alloc] initWithSize:size format:format] imageWithActions:^(UIGraphicsImageRendererContext *c) {
            [tinted drawAtPoint:CGPointMake((size.width - symbol.size.width) / 2, (size.height - symbol.size.height) / 2)];
        }];
    };
    // A row's picture isn't tinted by the car, so it gets one for each look.
    UIImageAsset *both = [UIImageAsset new];
    UITraitCollection *light = [UITraitCollection traitCollectionWithUserInterfaceStyle:UIUserInterfaceStyleLight];
    UITraitCollection *dark = [UITraitCollection traitCollectionWithUserInterfaceStyle:UIUserInterfaceStyleDark];
    [both registerImage:drawn(UIColor.blackColor, UIUserInterfaceStyleLight) withTraitCollection:light];
    [both registerImage:drawn(UIColor.whiteColor, UIUserInterfaceStyleDark) withTraitCollection:dark];
    return [both imageWithTraitCollection:dark];
}

// ---- Lists ----

// One list on the screen, and the rows it was last given.
@interface AeriCarList : NSObject
@property NSString *name;
@property CPListTemplate *page;
@property NSDictionary *shown;
// Its rows by the song they play, to mark the one playing.
@property NSMutableArray<CPListItem *> *items;
@property NSMutableArray<NSString *> *songs;
@end
@implementation AeriCarList
@end

@interface AeriCarDelegate : UIResponder <CPTemplateApplicationSceneDelegate, CPInterfaceControllerDelegate, CPTabBarTemplateDelegate, CPNowPlayingTemplateObserver>
@property CPInterfaceController *controller;
@property CPTabBarTemplate *tabs;
// The tabs' lists and the ones opened, by name.
@property NSMutableDictionary<NSString *, AeriCarList *> *lists;
@property NSDictionary *state;
@property NSCache<NSString *, UIImage *> *covers;
// Rows waiting for a cover, by its address.
@property NSMutableDictionary<NSString *, NSMutableArray<void (^)(UIImage *)> *> *waiting;
// A page is on its way in: CarPlay throws if another is pushed meanwhile.
@property BOOL moving;
@end

// The car connected now, if any. Main thread only.
static AeriCarDelegate *car;
static NSString *const QUEUE = @"\"Queue\"";

@implementation AeriCarDelegate

- (void)templateApplicationScene:(CPTemplateApplicationScene *)scene didConnectInterfaceController:(CPInterfaceController *)controller {
    car = self;
    self.controller = controller;
    self.lists = [NSMutableDictionary new];
    self.covers = [NSCache new];
    self.covers.countLimit = 400;
    self.waiting = [NSMutableDictionary new];
    self.state = nil;
    self.tabs = nil;
    self.moving = NO;
    controller.delegate = self;
    CPNowPlayingTemplate *now = CPNowPlayingTemplate.sharedTemplate;
    [now addObserver:self];
    now.upNextButtonEnabled = YES;
    // Something to show at once: when the car started the app, the lists take a moment.
    CPListTemplate *wait = [[CPListTemplate alloc] initWithTitle:@"Aeri" sections:@[]];
    if (@available(iOS 18.4, *)) wait.showsSpinnerWhileEmpty = YES;
    [controller setRootTemplate:wait animated:NO completion:nil];
    tell(@{@"Connected" : @YES});
}

- (void)templateApplicationScene:(CPTemplateApplicationScene *)scene didDisconnectInterfaceController:(CPInterfaceController *)controller {
    [CPNowPlayingTemplate.sharedTemplate removeObserver:self];
    self.controller = nil;
    self.tabs = nil;
    self.lists = nil;
    self.waiting = nil;
    self.covers = nil;
    if (car != self) return;
    car = nil;
    tell(@{@"Connected" : @NO});
}

// What the lists hold now, as src/ui/car.rs has it.
- (void)show:(NSDictionary *)state {
    if (!self.controller) return;
    self.state = state;
    NSMutableArray<CPListTemplate *> *pages = [NSMutableArray new];
    for (NSDictionary *list in state[@"tabs"]) {
        AeriCarList *l = [self list:list[@"name"] title:list[@"title"]];
        if (!self.tabs) {
            l.page.tabTitle = list[@"title"];
            l.page.tabImage = [UIImage systemImageNamed:list[@"symbol"] ?: @"music.note"];
        }
        [self fill:l with:list];
        [pages addObject:l.page];
    }
    if (!self.tabs && pages.count) {
        self.tabs = [[CPTabBarTemplate alloc] initWithTemplates:pages];
        self.tabs.delegate = self;
        [self.controller setRootTemplate:self.tabs animated:NO completion:nil];
    }
    // Only ones still up: a list just left may be in here once more.
    for (NSDictionary *list in state[@"open"]) {
        AeriCarList *l = self.lists[list[@"name"]];
        if (l) [self fill:l with:list];
    }
    [self markPlaying];
    [self nowPlayingButtons];
}

- (AeriCarList *)list:(NSString *)name title:(NSString *)title {
    AeriCarList *l = self.lists[name];
    if (l) return l;
    l = [AeriCarList new];
    l.name = name;
    l.page = [[CPListTemplate alloc] initWithTitle:title sections:@[]];
    l.page.userInfo = name;
    if (@available(iOS 18.4, *)) l.page.showsSpinnerWhileEmpty = YES;
    self.lists[name] = l;
    return l;
}

- (void)fill:(AeriCarList *)l with:(NSDictionary *)list {
    if ([l.shown isEqualToDictionary:list]) return;
    BOOL loading = [list[@"loading"] boolValue];
    BOOL sameRows = l.shown && [l.shown[@"sections"] isEqualToArray:list[@"sections"]];
    l.shown = list;
    if (@available(iOS 18.4, *)) l.page.showsSpinnerWhileEmpty = loading;
    l.page.emptyViewTitleVariants = loading ? @[] : @[ list[@"empty"] ];
    // The same rows again would only lose the place scrolled to.
    if (sameRows) return;
    l.items = [NSMutableArray new];
    l.songs = [NSMutableArray new];
    NSUInteger room = CPListTemplate.maximumItemCount;
    NSMutableArray<CPListSection *> *sections = [NSMutableArray new];
    for (NSDictionary *section in list[@"sections"]) {
        if (!room || sections.count >= CPListTemplate.maximumSectionCount) break;
        NSMutableArray<CPListItem *> *items = [NSMutableArray new];
        for (NSDictionary *row in section[@"rows"]) {
            if (!room) break;
            room--;
            [items addObject:[self item:row in:l]];
        }
        [sections addObject:[[CPListSection alloc] initWithItems:items header:section[@"title"] sectionIndexTitle:nil]];
    }
    [l.page updateSections:sections];
}

- (CPListItem *)item:(NSDictionary *)row in:(AeriCarList *)l {
    NSString *symbol = row[@"symbol"], *cover = row[@"cover"], *opens = row[@"opens"], *tap = row[@"tap"], *title = row[@"title"];
    BOOL round = [row[@"round"] boolValue];
    NSString *key = cover ? [cover stringByAppendingString:round ? @"#round" : @""] : nil;
    UIImage *image = symbol ? symbolImage(symbol) : key ? [self.covers objectForKey:key] : nil;
    BOOL missing = !image;
    if (missing) image = symbolImage(@"music.note");
    CPListItem *item = [[CPListItem alloc] initWithText:title detailText:row[@"detail"] image:image];
    item.explicitContent = [row[@"explicit"] boolValue];
    if (opens) item.accessoryType = CPListItemAccessoryTypeDisclosureIndicator;
    if (missing && key) {
        __weak CPListItem *weak = item;
        [self want:cover then:^(UIImage *picture) { [weak setImage:picture]; } round:round key:key];
    }
    if (row[@"song"]) {
        item.playingIndicatorLocation = CPListItemPlayingIndicatorLocationTrailing;
        [l.items addObject:item];
        [l.songs addObject:row[@"song"]];
    }
    __weak AeriCarDelegate *weakSelf = self;
    item.handler = ^(id<CPSelectableListItem> i, dispatch_block_t done) {
        if (opens) [weakSelf open:opens title:title done:done];
        else {
            if (tap) tellOf(@"Tap", tap);
            [weakSelf nowPlaying:done];
        }
    };
    return item;
}

- (void)want:(NSString *)cover then:(void (^)(UIImage *))then round:(BOOL)round key:(NSString *)key {
    NSCache *covers = self.covers;
    void (^fit)(UIImage *) = ^(UIImage *picture) {
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
            UIImage *made = fitted(picture, round);
            dispatch_async(dispatch_get_main_queue(), ^{
                [covers setObject:made forKey:key];
                then(made);
            });
        });
    };
    if (self.waiting[cover]) { [self.waiting[cover] addObject:fit]; return; }
    self.waiting[cover] = [NSMutableArray arrayWithObject:fit];
    tell(@{@"Cover" : cover});
}

- (void)cover:(NSString *)uri picture:(UIImage *)picture {
    NSArray<void (^)(UIImage *)> *waiting = self.waiting[uri];
    [self.waiting removeObjectForKey:uri];
    if (picture) for (void (^then)(UIImage *) in waiting) then(picture);
}

- (void)markPlaying {
    NSArray *playing = self.state[@"playing"];
    for (AeriCarList *l in self.lists.allValues)
        for (NSUInteger i = 0; i < l.items.count; i++) {
            BOOL on = [playing containsObject:l.songs[i]];
            if (l.items[i].playing != on) l.items[i].playing = on;
        }
}

// ---- Getting around ----

- (void)push:(CPTemplate *)page done:(dispatch_block_t)done {
    if (self.moving || !self.controller) { if (done) done(); return; }
    self.moving = YES;
    void (^end)(BOOL, NSError *) = ^(BOOL ok, NSError *error) {
        self.moving = NO;
        if (error) NSLog(@"aeri: car: %@", error);
        if (done) done();
    };
    if (self.controller.topTemplate == page) end(YES, nil);
    else if ([self.controller.templates containsObject:page]) [self.controller popToTemplate:page animated:YES completion:end];
    else [self.controller pushTemplate:page animated:YES completion:end];
}

- (void)open:(NSString *)name title:(NSString *)title done:(dispatch_block_t)done {
    if (self.moving) { if (done) done(); return; }
    AeriCarList *l = [self list:name title:title];
    tellOf(@"Shown", name);
    [self push:l.page done:done];
}

- (void)nowPlaying:(dispatch_block_t)done { [self push:CPNowPlayingTemplate.sharedTemplate done:done]; }

- (void)tabBarTemplate:(CPTabBarTemplate *)bar didSelectTemplate:(CPTemplate *)page {
    if ([page.userInfo isKindOfClass:NSString.class]) tellOf(@"Shown", page.userInfo);
}

// A list gone back from is let go; one with another on top of it stays.
- (void)templateDidDisappear:(CPTemplate *)page animated:(BOOL)animated {
    NSString *name = [page.userInfo isKindOfClass:NSString.class] ? page.userInfo : nil;
    if (!name || !self.lists[name] || [self.tabs.templates containsObject:page] || [self.controller.templates containsObject:page]) return;
    [self.lists removeObjectForKey:name];
    tellOf(@"Closed", name);
}

- (void)nowPlayingTemplateUpNextButtonTapped:(CPNowPlayingTemplate *)now {
    [self open:QUEUE title:self.state[@"up_next"] done:nil];
}

- (void)nowPlayingButtons {
    NSDictionary *s = self.state;
    CPNowPlayingTemplate *now = CPNowPlayingTemplate.sharedTemplate;
    NSArray *want = @[ s[@"shuffle"], s[@"repeat"], s[@"liked"] ?: NSNull.null ];
    static NSArray *have;
    if (now.nowPlayingButtons.count && [have isEqualToArray:want]) return;
    have = want;
    now.upNextTitle = s[@"up_next"];
    CPNowPlayingButton * (^button)(NSString *, BOOL, NSString *) = ^(NSString *symbol, BOOL on, NSString *event) {
        UIImageSymbolConfiguration *size = [UIImageSymbolConfiguration configurationWithPointSize:CPNowPlayingButtonMaximumImageSize.height * 0.8];
        CPNowPlayingImageButton *b = [[CPNowPlayingImageButton alloc] initWithImage:[UIImage systemImageNamed:symbol withConfiguration:size] handler:^(CPNowPlayingButton *x) { tell(event); }];
        b.selected = on;
        return (CPNowPlayingButton *)b;
    };
    NSMutableArray<CPNowPlayingButton *> *buttons = [NSMutableArray new];
    [buttons addObject:button(@"shuffle", [s[@"shuffle"] boolValue], @"Shuffle")];
    if ([s[@"liked"] isKindOfClass:NSNumber.class]) {
        BOOL liked = [s[@"liked"] boolValue];
        [buttons addObject:button(liked ? @"heart.fill" : @"heart", liked, @"Like")];
    }
    NSString *repeat = s[@"repeat"];
    [buttons addObject:button([repeat isEqualToString:@"one"] ? @"repeat.1" : @"repeat", ![repeat isEqualToString:@"off"], @"Repeat")];
    [now updateNowPlayingButtons:buttons];
}
@end

// ---- From src/ui/car.rs, on any thread ----

void aeri_car_show(const char *state) {
    NSData *data = [NSData dataWithBytes:state length:strlen(state)];
    dispatch_async(dispatch_get_main_queue(), ^{
        NSDictionary *s = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if ([s isKindOfClass:NSDictionary.class]) [car show:s];
    });
}

// No bytes: there's no such picture.
void aeri_car_cover(const char *uri, const uint8_t *bytes, size_t len) {
    NSString *u = [NSString stringWithUTF8String:uri];
    NSData *data = len ? [NSData dataWithBytes:bytes length:len] : nil;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        UIImage *picture = data ? [UIImage imageWithData:data] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{ [car cover:u picture:picture]; });
    });
}
