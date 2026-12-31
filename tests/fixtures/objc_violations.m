// expect: no-nslog, no-empty-catch, no-string-literal-compare, no-yes-compare
// expect: weak-delegate, prefer-copy-property, missing-super-call
// expect: no-printf, no-unsafe-fn, no-malloc, no-goto, no-sizeof-ptr
// expect: no-implicit-fallthrough, no-empty-if, no-void-main
// expect: no-empty-function, todo-comment, max-params, max-depth
#import <UIKit/UIKit.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

@protocol LoaderDelegate <NSObject>
@end

@interface Loader : UIViewController
@property (nonatomic, strong) id<LoaderDelegate> delegate;
@property (nonatomic, strong) NSString *name;
@property (nonatomic, strong) void (^completion)(BOOL ok);
@end

@implementation Loader

// TODO: load something
- (void)viewDidLoad {
    self.name = @"loader";
}

- (void)nothing {
}

- (void)loadA:(int)a b:(int)b c:(int)c d:(int)d e:(int)e {
    NSLog(@"%@", self.name);
    if (self.name == @"loader") {
    }
    if (self.isViewLoaded == YES) {
        @try {
            [self nothing];
        } @catch (NSException *exception) {
        }
    }
    for (int i = 0; i < a; i++) {
        while (b) {
            if (c) {
                if (d) {
                    if (e) {
                        b--;
                    }
                }
            }
        }
    }
}

@end

void copy(int kind, const char *from) {
    char *to = malloc(sizeof(from));
    switch (kind) {
        case 1:
            strcpy(to, from);
        case 2:
            goto end;
    }
end:
    printf("%s", to);
}

void main() {
    copy(1, "a");
}
