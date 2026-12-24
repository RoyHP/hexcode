#!/usr/bin/perl
# A stand-in for the agent's `attach` in the tests of `drops`: a session
# whose program does nothing but write down what it is sent, byte for byte,
# in `typed` in the home folder. What is put in `say` there it prints, once;
# and it is told to end by a file `end`. With a file `gap` there it is one
# that was joined late: the first of what it printed is gone, and `gap`
# holds what its agent says was asked in that (nothing, for an agent from
# before that was said). What it had printed before it was joined, and is
# still held, is in a file `late`: it is sent once there is a file `flow`.
# Asked to end, it does not for as long as there is a file `stay`. What it
# is to say it can do is in `can`, if it is to say anything; and what
# pictures it is asked for goes in `asked`. Its connection goes, once, when
# there is a file `cut`; and whether the last words are wanted goes in `last`,
# each time that is said.
use strict; use warnings; use IO::Select;
binmode STDIN; binmode STDOUT;
exit 2 if ($ARGV[0] // '') ne 'attach';
my $home = $ENV{HOME};
sub frame { my ($kind, $body) = @_; syswrite STDOUT, $kind . pack('N', length $body) . $body }
sub take { my ($n, $all) = ($_[0], ''); while (length $all < $n) { sysread(STDIN, $all, $n - length $all, length $all) or exit 0 } $all }
syswrite STDOUT, "\x1eHEXCODE-AGENT-1\x1e\n";
if (open my $can, '<:raw', "$home/can") { local $/; frame('C', <$can>) }
my ($in, $at, $asked, $late) = (IO::Select->new(\*STDIN), 0, 0, '');
while (1) {
    if ($at && -e "$home/say" && rename "$home/say", "$home/said.$$") {
        open my $said, '<:raw', "$home/said.$$" or die;
        local $/; frame('O', <$said>);
    }
    if (length $late && -e "$home/flow") { frame('O', $late); $late = '' }
    if ($at && -e "$home/end") { unlink "$home/end"; frame('X', '{"code":1,"seen_out":true}'); exit 0 }
    if ($at && -e "$home/cut") { unlink "$home/cut"; exit 1 }
    if ($asked && !-e "$home/stay") { frame('X', '{"code":0,"seen_out":true}'); exit 0 }
    next if !$in->can_read(0.01);
    my ($kind, $length) = unpack 'aN', take(5);
    my $body = $length ? take($length) : '';
    if ($kind eq 'H') {
        ($at) = $body =~ /"offset":(\d+)/;
        my ($gap, $modes) = ('false', '');
        if (open my $lost, '<:raw', "$home/gap") {
            ($gap, $at) = ('true', $at + 1000);
            local $/; $modes = <$lost> // '';
            $modes = qq(,"modes":$modes) if length $modes;
        }
        if (open my $held, '<:raw', "$home/late") { local $/; $late = <$held> }
        my $live = $at + length $late;
        frame('W', qq({"offset":$at,"gap":$gap,"live_from":$live,"fresh":true,"sees_out":true$modes}));
        $at = 1;
    }
    elsif ($kind eq 'I') { open my $typed, '>>:raw', "$home/typed" or die; syswrite $typed, $body }
    elsif ($kind eq 'F') { open my $asked, '>>:raw', "$home/asked" or die; syswrite $asked, "$body\n" }
    elsif ($kind eq 'G' && $body =~ /"ping":(\d+)/) { frame('G', qq({"pong":$1})) }
    elsif ($kind eq 'L') { open my $last, '>>', "$home/last" or die; syswrite $last, ord $body }
    elsif ($kind eq 'K') { $asked = 1 }
}
